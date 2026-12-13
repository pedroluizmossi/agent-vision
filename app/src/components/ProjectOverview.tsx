import { useMemo, useState } from "react";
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
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { toast } from "@ui-sdk/react/toast";
import { AlertTriangleIcon, ClipboardCopyIcon, NewspaperIcon, Trash2Icon } from "lucide-react";
import { api, type JournalEntry, type OverviewData, type OverviewFormat, type OverviewRequest, type Project } from "@/api";
import { useUpdateProject } from "@/lib/daemon";
import { dateTime, money } from "@/lib/format";
import { isRunning, useLatestJob } from "@/lib/jobs";
import { useCreateOverview, useDeleteJournal, useJournal } from "@/lib/journal";
import { JobStatusLine } from "./JobStatusLine";
import { Markdown } from "./Content";
import { EstimateDetails } from "./SummaryPanel";
import { defineControl } from "@/lib/control-actions";

const generateAction = defineControl("projectOverview.generate", "overview.generate");
const copyAction = defineControl("projectOverview.copy", "overview.copy");
const deleteAction = defineControl("projectOverview.delete", "overview.delete");


const PERIODS = ["day", "week", "month"] as const;
type Period = (typeof PERIODS)[number];
const FORMATS: OverviewFormat[] = ["standup", "changelog", "report"];
const DAYS: Record<Period, number> = { day: 1, week: 7, month: 30 };

const newController = () => createAlertDialogController();

/** O período até agora, em ISO. */
export function periodRange(period: Period, now = Date.now()): { from: string; to: string } {
  return { from: new Date(now - DAYS[period] * 86_400_000).toISOString(), to: new Date(now).toISOString() };
}

/**
 * Panorama do projeto num período (decisão 0014): lê os resumos das tarefas e sessões do período e, das que
 * não têm, resume antes ou usa a evidência encurtada, como o usuário escolher. Só roda depois da estimativa.
 */
export function ProjectOverview({ project }: { project: Project }) {
  const { t } = useTranslation();
  const [period, setPeriod] = useState<Period>("week");
  const [format, setFormat] = useState<OverviewFormat>("standup");
  const [summarizeMissing, setSummarizeMissing] = useState(false);
  const [request, setRequest] = useState<OverviewRequest | null>(null);
  const [controller] = useState(newController);
  const [selected, setSelected] = useState<string | null>(null);
  const overviews = useJournal({ project: project.id, level: "overview", limit: 20 });
  const create = useCreateOverview();
  const job = useLatestJob("journal.overview", `project:${project.id}`);
  const running = create.isPending || (job !== undefined && isRunning(job));
  const remove = useDeleteJournal();
  const update = useUpdateProject();
  const estimate = useQuery({
    queryKey: ["journal-overview-estimate", request],
    queryFn: () => api.estimateOverview(request!),
    enabled: request !== null,
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });
  const list = useMemo(() => overviews.data ?? [], [overviews.data]);
  const entry = list.find((item) => item.id === selected) ?? list[0];

  const ask = () => {
    setRequest({ project_id: project.id, ...periodRange(period), format, missing: summarizeMissing ? "summarize" : "evidence" });
    controller.open();
  };
  const run = (body: OverviewRequest) => {
    create.mutate(body, {
      onSuccess: () => setSelected(null),
      onError: (error) => toast.error(t("overview.error"), { description: error.message }),
    });
  };
  const data = estimate.data;
  const summaries = data?.summaries;
  const total = data && {
    ...data,
    input_tokens: data.input_tokens + (summaries?.input_tokens ?? 0),
    output_tokens: data.output_tokens + (summaries?.output_tokens ?? 0),
  };

  return (
    <section aria-labelledby="pv-overview" className="flex flex-col gap-3">
      <h2 id="pv-overview" className="text-sm font-medium">{t("overview.title")}</h2>
      <div className="flex flex-wrap items-end gap-3">
        <Field>
          <FieldLabel>{t("overview.period")}</FieldLabel>
          <Select value={period} onValueChange={(value) => PERIODS.includes(value as Period) && setPeriod(value as Period)}
            items={PERIODS.map((value) => ({ value, label: t(`overview.period.${value}`) }))}>
            <SelectTrigger className="min-w-36 justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {PERIODS.map((value) => <SelectItem key={value} value={value}>{t(`overview.period.${value}`)}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel>{t("overview.format")}</FieldLabel>
          <Select value={format} onValueChange={(value) => FORMATS.includes(value as OverviewFormat) && setFormat(value as OverviewFormat)}
            items={FORMATS.map((value) => ({ value, label: t(`overview.format.${value}`) }))}>
            <SelectTrigger className="min-w-36 justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {FORMATS.map((value) => <SelectItem key={value} value={value}>{t(`overview.format.${value}`)}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
        <label className="flex items-center gap-2 pb-2 text-sm">
          <Switch checked={summarizeMissing} onCheckedChange={setSummarizeMissing}><SwitchThumb /></Switch>
          {t("overview.summarizeMissing")}
        </label>
        <Button {...generateAction.button(ask, { disabled: running })} className="bg-primary text-primary-fg border-primary mb-0.5">
          <NewspaperIcon aria-hidden /> {t("overview.generate")}
        </Button>
      </div>
      <label className="text-muted-fg flex items-center gap-2 text-xs">
        <Switch checked={project.local_summaries ?? false} disabled={update.isPending}
          onCheckedChange={(local) => update.mutate({ id: project.id, local_summaries: local }, {
            onError: (error) => toast.error(t("overview.localError"), { description: error.message }),
          })}>
          <SwitchThumb />
        </Switch>
        {t("overview.localOnly")}
      </label>
      {running ? <JobStatusLine job={job} text={t("overview.running")} /> : job?.status === "failed" && (
        <p role="alert" className="text-failed text-sm [overflow-wrap:anywhere]">{t("overview.failed", { error: job.error ?? "" })}</p>
      )}
      {entry && (
        <article aria-label={t("overview.result")} className="border-line flex flex-col gap-2 rounded-lg border p-3">
          <div className="flex flex-wrap items-center gap-2 text-xs">
            {list.length > 1 ? (
              <Select value={entry.id} onValueChange={(value) => setSelected(value as string)}
                items={list.map((item) => ({ value: item.id, label: t("overview.versionValue", { version: item.version, date: dateTime(item.created_at) }) }))}>
                <SelectTrigger aria-label={t("overview.version")} className="text-xs"><SelectValue /></SelectTrigger>
                <SelectContent>
                  {list.map((item) => (
                    <SelectItem key={item.id} value={item.id}>{t("overview.versionValue", { version: item.version, date: dateTime(item.created_at) })}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : (
              <span className="text-muted-fg">{t("overview.versionValue", { version: entry.version, date: dateTime(entry.created_at) })}</span>
            )}
            <span className="text-muted-fg">
              {entry.provider}{entry.model && ` · ${entry.model}`}{entry.cost_usd !== null && ` · ${money(entry.cost_usd)}`}
            </span>
            <Button className="ms-auto h-7 px-2" aria-label={t("overview.copy")} title={t("overview.copy")}
              {...copyAction.button(() => void navigator.clipboard.writeText(entry.text).then(() => toast.success(t("taskSummary.copied"))))}>
              <ClipboardCopyIcon aria-hidden className="size-3.5" />
            </Button>
            <Button className="h-7 px-2" aria-label={t("overview.delete")} title={t("overview.delete")}
              {...deleteAction.button(() => remove.mutate(entry.id, { onSuccess: () => setSelected(null) }), { disabled: remove.isPending })}>
              <Trash2Icon aria-hidden className="size-3.5" />
            </Button>
          </div>
          <FailedSources entry={entry} />
          <Markdown text={entry.text} className="text-sm" />
        </article>
      )}
      <AlertDialog controller={controller} onOpenChange={(open, details) => {
        if (!open && details.returnValue === "confirm" && request) run(request);
      }}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t("overview.confirmTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">
            {data ? t("overview.confirmDescription", { count: data.sources.length, missing: data.missing }) : t("taskSummary.estimate.loading")}
          </AlertDialogDescription>
          {estimate.isError && <p role="alert" className="text-failed text-sm">{estimate.error.message}</p>}
          {total && <EstimateDetails estimate={total} />}
          {data && data.missing > 0 && (
            <p className="text-muted-fg text-xs">
              {t(summarizeMissing ? "overview.missingSummarize" : "overview.missingEvidence", { count: data.missing })}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("taskSummary.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" disabled={!data || !!data.blocked} className="bg-primary text-primary-fg border-primary">
              {t("taskSummary.confirm.run")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}

/** As origens cujo resumo falhou ao gerar o panorama: entraram pela evidência encurtada. */
function FailedSources({ entry }: { entry: JournalEntry }) {
  const { t } = useTranslation();
  const failed = (entry.data as OverviewData | null)?.failed ?? [];
  if (failed.length === 0) return null;
  return (
    <div role="note" className="border-line bg-muted/40 flex flex-col gap-1 rounded-md border p-2 text-xs">
      <p className="flex items-center gap-1.5 font-medium">
        <AlertTriangleIcon aria-hidden className="text-failed size-3.5 shrink-0" />
        {t("overview.failedSources", { count: failed.length })}
      </p>
      <ul className="text-muted-fg flex flex-col gap-0.5">
        {failed.map((item) => (
          <li key={JSON.stringify(item.target)} className="[overflow-wrap:anywhere]">
            <span className="text-fg">{item.title}</span>: {item.error}
          </li>
        ))}
      </ul>
    </div>
  );
}
