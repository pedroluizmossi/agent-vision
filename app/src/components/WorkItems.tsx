import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxStatus,
  ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { FieldDescription } from "@ui-sdk/react/field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { ChevronDownIcon, CircleDotIcon, ClipboardListIcon, ExternalLinkIcon, ListChecksIcon, XIcon } from "lucide-react";
import type { IntegrationProvider, WorkItem, WorkItemRef } from "@/api";
import { runAction } from "@/lib/actions";
import type { DelegateWorkItem, SourceTasksSummary } from "@/lib/work-items";
import { StatusDot } from "./StatusBadge";
import { cx } from "@/lib/cx";
import { useProjectIntegrations, useWorkItems, workItemQuery } from "@/lib/daemon";
import { openExternal } from "@/lib/links";
import { isBuiltinProvider, itemNumber, parseItemLink, sourceOfLink, sourceBrand, sourceItemLabel, sourceName } from "@/lib/work-item-sources";
import { defineControl } from "@/lib/control-actions";

const unlinkAction = defineControl("workItems.unlink", "workItems.unlink");


/** `#12` no GitHub; `Bug 345` ou `#345` no Azure DevOps; o próprio id numa fonte de plugin. */
export function workItemNumber(item: Pick<WorkItem, "provider" | "id"> & { kind?: string | null }) {
  return itemNumber(item.provider, item.id, item.kind);
}

/** Abre o Delegar com o projeto e o item já escolhidos. */
export function delegateWorkItem(projectId: string, item: WorkItem) {
  runAction("tasks.delegate", { kind: "work-item", projectId, item } satisfies DelegateWorkItem);
}

/** Quantas tarefas saíram do item, com a cor do estado (rodando, se alguma está ativa). */
export function SourceTasksBadge({ summary }: { summary: SourceTasksSummary }) {
  const { t } = useTranslation();
  if (!summary.status) return null;
  const label = t("workItems.tasks", { count: summary.count, status: t(`task.status.${summary.status}`) });
  return (
    <span role="img" aria-label={label} title={label} className="text-muted-fg inline-flex shrink-0 items-center gap-1 text-xs tabular-nums">
      <StatusDot status={summary.status} />
      {summary.count}
    </span>
  );
}

export const toWorkItemRef = (item: WorkItem): WorkItemRef => ({
  provider: item.provider,
  id: item.id,
  title: item.title,
  url: item.url,
});

/** Ícone da fonte: os das embutidas, um genérico nas outras. */
export function ProviderIcon({ provider, className }: { provider: IntegrationProvider; className?: string }) {
  const Icon = provider === "github" ? CircleDotIcon : provider === "azure_devops" ? ClipboardListIcon : ListChecksIcon;
  return <Icon aria-hidden className={cx("text-brand shrink-0", className)} />;
}

/** Link para a issue/work item de origem, aberto no navegador do sistema. */
export function WorkItemLink({ source, className }: { source: WorkItemRef; className?: string }) {
  const { t } = useTranslation();
  return (
    <a
      href={source.url}
      draggable={false}
      data-brand={sourceBrand(source.provider)}
      title={t("workItems.open", { title: source.title })}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        openExternal(source.url).catch((err: Error) =>
          toast.error(t("workItems.openError"), { description: err.message }),
        );
      }}
      className={cx("inline-flex min-w-0 items-center gap-1 no-underline hover:underline", className)}
    >
      <ProviderIcon provider={source.provider} className="size-3.5" />
      <span className="shrink-0 font-medium tabular-nums">{itemNumber(source.provider, source.id)}</span>
      <span className="truncate">{source.title}</span>
    </a>
  );
}

export function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}

/**
 * Escolhe uma issue (GitHub) ou work item (Azure DevOps) do projeto para delegar a partir dela.
 * Não aparece quando o remote do projeto não é de nenhum dos dois.
 */
export function WorkItemPicker({
  projectId,
  value,
  onChange,
}: {
  projectId: string;
  value: WorkItemRef | null;
  onChange: (item: WorkItem | null) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const sources = useProjectIntegrations(projectId).data ?? [];
  const [chosen, setChosen] = useState<IntegrationProvider | null>(null);
  // O item vinculado decide a fonte; senão, a escolhida ou a primeira.
  const base = sources.find((s) => s.provider === (value?.provider ?? chosen)) ?? sources[0];
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [picking, setPicking] = useState(false);
  const typed = useDebounced(query.trim(), 300);
  // Um link colado busca o item pelo número, na fonte em que ele mora; de outro lugar, o mesmo número seria outro item.
  const link = parseItemLink(typed);
  const linked = link && sourceOfLink(link, sources);
  const foreign = link !== null && !linked;
  const integration = linked ?? base;
  const q = linked ? link.id : typed;
  const provider = integration?.provider ?? "";
  const items = useWorkItems(projectId, provider, q, open && !foreign && integration?.available === true);
  const byId = new Map((items.data ?? []).map((item) => [item.id, item]));

  if (!integration || !base) return null;
  // "Issue do GitHub" nas embutidas; o nome que o daemon manda numa fonte de plugin.
  const label = isBuiltinProvider(provider) ? sourceItemLabel(t, provider) : sourceName(t, provider, integration);
  // Projeto com repositório no GitHub e board no Azure DevOps: escolhe de onde puxar.
  const switcher = sources.length > 1 && !value && (
    <SegmentedControl
      aria-label={t("workItems.source")}
      value={provider}
      onValueChange={(next) => {
        if (typeof next !== "string") return;
        setChosen(next);
        setQuery("");
      }}
      className="w-full [&>button]:flex-1"
    >
      <SegmentedControlIndicator />
      {sources.map((source) => (
        <SegmentedControlItem key={source.provider} value={source.provider}>
          {sourceName(t, source.provider, source)}
        </SegmentedControlItem>
      ))}
    </SegmentedControl>
  );

  if (!integration.available) {
    return (
      <div className="flex flex-col gap-1">
        {switcher}
        <span className="text-sm font-medium">{label}</span>
        <FieldDescription>{t("workItems.missingCli", { binary: integration.binary, repo: integration.label })}</FieldDescription>
      </div>
    );
  }

  const pick = async (id: string) => {
    setPicking(true);
    try {
      onChange(await qc.fetchQuery(workItemQuery(projectId, provider, id)));
    } catch (e) {
      toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setPicking(false);
    }
  };

  if (value) {
    return (
      <div className="flex flex-col gap-1" data-brand={sourceBrand(provider)}>
        <span className="text-sm font-medium">{label}</span>
        <div className="border-line flex min-w-0 items-center gap-2 rounded-lg border px-2 py-1.5 text-sm">
          <WorkItemLink source={value} className="flex-1" />
          <Button
            aria-label={t("workItems.unlink")}
            title={t("workItems.unlink")}
            {...unlinkAction.button(() => onChange(null))}
            className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
          >
            <XIcon aria-hidden className="size-3.5" />
          </Button>
        </div>
        <FieldDescription>{t("workItems.linkedHint")}</FieldDescription>
      </div>
    );
  }

  return (
    <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]" data-brand={sourceBrand(provider)}>
      {switcher}
      <Combobox
        // A fonte do link não remonta o campo, senão o texto colado se perderia.
        key={base.provider}
        value={null}
        onValueChange={(id) => {
          if (typeof id === "string" && id) void pick(id);
        }}
        items={(foreign ? [] : (items.data ?? [])).map((item) => ({ value: item.id, label: `${workItemNumber(item)} ${item.title}` }))}
        filter={false}
        status={items.isFetching ? "loading" : items.isError ? "error" : "idle"}
        onQueryChange={(next, details) => {
          if (details.reason === "input-change" || details.reason === "clear-press") setQuery(next);
        }}
        onOpenChange={setOpen}
        disabled={picking}
      >
        <ComboboxLabel className="flex items-center gap-1.5">
          <ProviderIcon provider={provider} className="size-3.5" />
          {label}
        </ComboboxLabel>
        <div className="flex items-center gap-1">
          <ComboboxInput
            placeholder={t(picking ? "workItems.loading" : "workItems.placeholder")}
            spellCheck={false}
            className="min-w-0 flex-1"
          />
          <ComboboxTrigger aria-label={t("workItems.show", { label })}>
            <ChevronDownIcon aria-hidden />
          </ComboboxTrigger>
        </div>
        <ComboboxContent>
          <ComboboxStatus>
            {(state) =>
              state.status === "error"
                ? items.error?.message ?? t("workItems.loadError")
                : state.loading
                  ? t("workItems.searching")
                  : t("workItems.count", { count: state.count })
            }
          </ComboboxStatus>
          <ComboboxEmpty>
            {(state) => (state.empty && !state.loading && !items.isError ? t(foreign ? "workItems.foreignLink" : "workItems.empty") : null)}
          </ComboboxEmpty>
          <ComboboxList className="max-h-64 overflow-y-auto">
            {(state) =>
              (state.items as { value: string; label: string }[]).map(({ value: id, label: itemLabel }) => {
                const item = byId.get(id);
                return (
                  <ComboboxItem key={id} value={id} label={itemLabel} aria-label={itemLabel} className="flex flex-col items-start gap-0.5">
                    <span className="flex w-full min-w-0 items-center gap-2">
                      <span className="text-muted-fg shrink-0 text-xs tabular-nums">{item && workItemNumber(item)}</span>
                      <span className="min-w-0 truncate font-medium">{item?.title}</span>
                    </span>
                    {item && (item.state || item.column || item.labels.length > 0 || item.assignees.length > 0) && (
                      <span className="text-muted-fg truncate text-xs">
                        {[item.column ?? item.state, ...item.labels, ...item.assignees.map((a) => `@${a}`)]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    )}
                  </ComboboxItem>
                );
              })
            }
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
      <FieldDescription className="flex items-center gap-1">
        {t("workItems.hint", { repo: integration.label })}
        {integration.url && (
          <a
            href={integration.url}
            onClick={(e) => {
              e.preventDefault();
              void openExternal(integration.url);
            }}
            aria-label={t("workItems.openRepo", { repo: integration.label })}
            className="text-muted-fg inline-flex"
          >
            <ExternalLinkIcon aria-hidden className="size-3" />
          </a>
        )}
      </FieldDescription>
    </div>
  );
}
