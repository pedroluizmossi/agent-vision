import { RowMenu } from "@/components/menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  createAlertDialogController,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { AlertTriangleIcon, ClipboardCopyIcon, FileTextIcon, RefreshCwIcon, SparklesIcon, Trash2Icon } from "lucide-react";
import { api, type JournalEntry, type JournalTarget, type SummaryEstimate, type SummaryProviderInfo } from "@/api";
import { count, dateTime, money } from "@/lib/format";
import { JobStatusLine } from "./JobStatusLine";
import { isRunning, useLatestJob } from "@/lib/jobs";
import {
  SUMMARY_SECTIONS,
  commitDraft,
  prDraft,
  summaryMarkdown,
  summaryOf,
  targetKey,
  targetQuery,
  useCreateSummary,
  useDeleteJournal,
  useJournal,
  type SummarySection,
} from "@/lib/journal";
import { defineControl } from "@/lib/control-actions";

const updateAction = defineControl("summaryPanel.update", "taskSummary.update");
const copyAction = defineControl("taskSummary.copy", "taskSummary.export");
const regenerateAction = defineControl("summaryPanel.regenerate", "taskSummary.regenerate");
const deleteAction = defineControl("summaryPanel.delete", "taskSummary.delete");


type Action = { update: boolean };

const newController = () => createAlertDialogController();

/** Os títulos das seções, traduzidos. */
export function useSectionTitles(): Record<SummarySection, string> {
  const { t } = useTranslation();
  return Object.fromEntries(SUMMARY_SECTIONS.map((key) => [key, t(`taskSummary.section.${key}`)])) as Record<SummarySection, string>;
}

/** Quem vai receber o conteúdo: o host da API ou a CLI. */
export function ProviderLabel({ provider }: { provider: SummaryProviderInfo }) {
  const { t } = useTranslation();
  const name = provider.kind === "cli" ? t("taskSummary.provider.cli", { agent: provider.name.replace(/^cli:/, "") }) : provider.name;
  return <>{provider.model ? `${name} · ${provider.model}` : name}</>;
}

/** A estimativa antes de rodar: provedor, aviso de saída da máquina, tokens, custo e trechos. */
export function EstimateDetails({ estimate }: { estimate: SummaryEstimate | { provider: SummaryProviderInfo; input_tokens: number; output_tokens: number; cost_usd: number | null; blocked: string | null; chunks?: number; calls?: number } }) {
  const { t } = useTranslation();
  const { provider } = estimate;
  return (
    <div className="flex flex-col gap-2 text-sm">
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-muted-fg">{t("taskSummary.estimate.provider")}</dt>
        <dd className="min-w-0 [overflow-wrap:anywhere]"><ProviderLabel provider={provider} /></dd>
        <dt className="text-muted-fg">{t("taskSummary.estimate.tokens")}</dt>
        <dd className="tabular-nums">{t("taskSummary.estimate.tokensValue", { input: count(estimate.input_tokens), output: count(estimate.output_tokens) })}</dd>
        <dt className="text-muted-fg">{t("taskSummary.estimate.cost")}</dt>
        <dd className="tabular-nums">{estimate.cost_usd === null ? t("taskSummary.estimate.costUnknown") : money(estimate.cost_usd)}</dd>
        {estimate.chunks !== undefined && estimate.chunks > 1 && (
          <>
            <dt className="text-muted-fg">{t("taskSummary.estimate.chunks")}</dt>
            <dd>{t("taskSummary.estimate.chunksValue", { count: estimate.chunks, calls: estimate.calls ?? estimate.chunks })}</dd>
          </>
        )}
      </dl>
      {provider.external && !estimate.blocked && (
        <p role="note" className="text-failed flex items-start gap-2">
          <AlertTriangleIcon aria-hidden className="mt-0.5 size-4 shrink-0" />
          {t("taskSummary.estimate.external", { host: provider.name })}
        </p>
      )}
      {estimate.blocked && <p role="alert" className="text-failed">{estimate.blocked}</p>}
    </div>
  );
}

function ConfirmSummary({ target, action, controller, onConfirm }: {
  target: JournalTarget;
  action: Action | null;
  controller: ReturnType<typeof newController>;
  onConfirm: (action: Action) => void;
}) {
  const { t } = useTranslation();
  const estimate = useQuery({
    queryKey: ["journal-estimate", target, action?.update],
    queryFn: () => api.estimateSummary(target, action?.update ?? false),
    enabled: action !== null,
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });
  const ready = estimate.data && !estimate.data.blocked;
  return (
    <AlertDialog controller={controller} onOpenChange={(open, details) => {
      if (!open && details.returnValue === "confirm" && action) onConfirm(action);
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">
          {t(action?.update ? "taskSummary.confirm.updateTitle" : "taskSummary.confirm.title")}
        </AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {estimate.data?.update && estimate.data.since !== null
            ? t("taskSummary.confirm.updateDescription", { count: estimate.data.items })
            : t("taskSummary.confirm.description")}
        </AlertDialogDescription>
        {estimate.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("taskSummary.estimate.loading")}</p>}
        {estimate.isError && <p role="alert" className="text-failed text-sm">{estimate.error.message}</p>}
        {estimate.data && <EstimateDetails estimate={estimate.data} />}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("taskSummary.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" disabled={!ready} className="bg-primary text-primary-fg border-primary">
            {t("taskSummary.confirm.run")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function SummaryBody({ entry }: { entry: JournalEntry }) {
  const { t } = useTranslation();
  const titles = useSectionTitles();
  const summary = summaryOf(entry);
  if (!summary) return <p className="text-muted-fg text-sm whitespace-pre-wrap">{entry.text}</p>;
  return (
    <div className="flex flex-col gap-4">
      {SUMMARY_SECTIONS.filter((key) => summary[key].length > 0).map((key) => (
        <section key={key} aria-label={titles[key]} className="flex flex-col gap-1.5">
          <h3 className="text-sm font-medium">{titles[key]}</h3>
          <ul className="flex flex-col gap-1 text-sm">
            {summary[key].map((item, index) => (
              <li key={index} className="flex items-start gap-2">
                <span aria-hidden className="bg-muted-fg mt-2 size-1 shrink-0 rounded-pill" />
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{item.text}</span>
                {item.sources.length > 0 && (
                  <span className="text-muted-fg shrink-0 font-mono text-xs" title={t("taskSummary.sources")}
                    aria-label={t("taskSummary.sourcesLabel", { list: item.sources.join(", ") })}>
                    {item.sources.map((at) => `#${at}`).join(" ")}
                  </span>
                )}
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/**
 * O resumo de uma tarefa ou sessão (decisão 0014): só roda por um clique, depois da estimativa. Gerar de
 * novo cria uma versão; **Atualizar** lê só o que veio depois do último resumo.
 */
export function SummaryPanel({ target, title }: { target: JournalTarget; title: string }) {
  const { t } = useTranslation();
  const titles = useSectionTitles();
  const versions = useJournal({ ...targetQuery(target), level: "summary", limit: 50 });
  const create = useCreateSummary();
  const job = useLatestJob("journal.summary", targetKey(target));
  const running = create.isPending || (job !== undefined && isRunning(job));
  const remove = useDeleteJournal();
  const [controller] = useState(newController);
  const [action, setAction] = useState<Action | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const list = versions.data ?? [];
  const deleteVersion = () => entry && remove.mutate(entry.id, { onSuccess: () => setSelected(null) });
  const entry = list.find((item) => item.id === selected) ?? list[0];
  const summary = summaryOf(entry);

  const ask = (update: boolean) => {
    setAction({ update });
    controller.open();
  };
  // O fim chega pelo cache dos jobs, que relê o diário e avisa: a tela pode já ter fechado.
  const run = ({ update }: Action) => {
    create.mutate({ target, update }, {
      onSuccess: () => setSelected(null),
      onError: (error) => toast.error(t("taskSummary.error"), { description: error.message }),
    });
  };
  const copy = async (kind: "markdown" | "pr" | "commit") => {
    if (!summary) return;
    const text = kind === "markdown" ? summaryMarkdown(summary, titles, title) : kind === "pr" ? prDraft(summary, titles, title) : commitDraft(summary, title);
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t("taskSummary.copied"));
    } catch (error) {
      toast.error(t("taskSummary.copyError"), { description: error instanceof Error ? error.message : undefined });
    }
  };

  const copyItem = (kind: "markdown" | "pr" | "commit") => copyAction.item(() => copy(kind), { disabled: !summary });
  const regenerateActionProps = regenerateAction.bind(() => ask(false), { disabled: running });
  const deleteActionProps = deleteAction.bind(deleteVersion, { disabled: remove.isPending, confirm: t("taskSummary.delete") });
  return (
    <section aria-label={t("taskSummary.title")} className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2">
        {entry ? (
          <>
            <Button {...updateAction.button(() => ask(true), { disabled: running })}>
              <RefreshCwIcon aria-hidden /> {t("taskSummary.update")}
            </Button>
            <Button {...regenerateActionProps.button}>
              <SparklesIcon aria-hidden /> {t("taskSummary.regenerate")}
            </Button>
            <Menu>
              <MenuTrigger disabled={!summary}>
                <FileTextIcon aria-hidden /> {t("taskSummary.export")}
              </MenuTrigger>
              <MenuContent className="min-w-56">
                {(["markdown", "pr", "commit"] as const).map((kind) => (
                  <MenuItem key={kind} value={kind} {...copyItem(kind)}>
                    <ClipboardCopyIcon aria-hidden className="size-3.5" /> {t(`taskSummary.copy.${kind}`)}
                  </MenuItem>
                ))}
              </MenuContent>
            </Menu>
            {list.length > 1 && (
              <Select value={entry.id} onValueChange={(value) => setSelected(value as string)}>
                <SelectTrigger aria-label={t("taskSummary.version")} className="text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {list.map((item) => (
                    <SelectItem key={item.id} value={item.id}>
                      {t("taskSummary.versionValue", { version: item.version, date: dateTime(item.created_at) })}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Button aria-label={t("taskSummary.delete")} title={t("taskSummary.delete")} className="ms-auto"
              {...deleteActionProps.button}>
              <Trash2Icon aria-hidden />
            </Button>
          </>
        ) : (
          <Button {...regenerateActionProps.button} className="bg-primary text-primary-fg border-primary">
            <SparklesIcon aria-hidden /> {t("taskSummary.generate")}
          </Button>
        )}
      </div>
      {running ? <JobStatusLine job={job} text={t("taskSummary.running")} /> : job?.status === "failed" && (
        <p role="alert" className="text-failed text-sm [overflow-wrap:anywhere]">{t("taskSummary.failed", { error: job.error ?? "" })}</p>
      )}
      {versions.isError && <p role="alert" className="text-failed text-sm">{versions.error.message}</p>}
      {!entry && versions.isSuccess && !running && <p className="text-muted-fg text-sm">{t("taskSummary.empty")}</p>}
      {entry && (
        <>
          <RowMenu items={<>
      {summary && (["markdown", "pr", "commit"] as const).map((kind) =>
        <MenuItem key={kind} {...copyItem(kind)}>{t(`taskSummary.copy.${kind}`)}</MenuItem>)}
      <MenuItem {...regenerateActionProps.item}>{t("taskSummary.regenerate")}</MenuItem>
      <MenuItem className="text-failed" {...deleteActionProps.item}>{t("taskSummary.delete")}</MenuItem>
    </>}><p className="text-muted-fg text-xs">
            {t("taskSummary.meta", {
              version: entry.version,
              date: dateTime(entry.created_at),
              provider: entry.model ? `${entry.provider ?? ""} · ${entry.model}` : entry.provider ?? "",
            })}
            {entry.cost_usd !== null && ` · ${money(entry.cost_usd)}`}
            {entry.external && ` · ${t("taskSummary.externalTag")}`}
          </p>
          <SummaryBody entry={entry} /></RowMenu>
        </>
      )}
      <ConfirmSummary target={target} action={action} controller={controller} onConfirm={run} />
    </section>
  );
}
