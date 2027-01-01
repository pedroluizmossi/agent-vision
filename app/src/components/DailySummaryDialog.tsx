import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { ClipboardCopyIcon, DownloadIcon, NotebookTextIcon } from "lucide-react";
import { useProjects, useSummaryTasks } from "@/lib/daemon";
import { SUMMARY_PERIODS, dailySummary, releaseNotes, summaryFileName, type SummaryPeriod } from "@/lib/daily-summary";
import { saveBlob } from "@/lib/image-actions";
import { useCostDisplay } from "@/lib/cost";
import { projectOf } from "@/lib/projects";
import { NO_PROJECT } from "@/lib/task-table";

const ALL = "__all";

/** Resumo do que os agents fizeram no período, em Markdown, para colar num status ou daily. */
export function DailySummaryDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [period, setPeriod] = useState<SummaryPeriod>("today");
  const [kind, setKind] = useState<"summary" | "notes">("summary");
  const [project, setProject] = useState(ALL);
  const query = useSummaryTasks(open);
  const projects = useProjects().data ?? [];
  // Sem as tarefas lidas não há resumo: "nenhuma tarefa" seria falso, e daria para copiar.
  const ready = query.data !== undefined;
  const options = [
    { value: ALL, label: t("table.allProjects") }, ...projects.map((p) => ({ value: p.id, label: p.name })), { value: NO_PROJECT, label: t("table.noProject") },
  ];
  // Um projeto removido depois de escolhido volta para todos.
  const only = options.some(({ value }) => value === project) ? project : ALL;
  const tasks = only === ALL ? query.data ?? []
    : (query.data ?? []).filter((task) => (projectOf(task.origin_dir ?? task.cwd, projects)?.id ?? NO_PROJECT) === only);
  const costMode = useCostDisplay();
  let text = "";
  if (open && ready) {
    const now = new Date();
    text = kind === "summary"
      ? dailySummary(tasks, projects, period, now, t, costMode)
      : releaseNotes(tasks, projects, period, now, t);
  }
  const copy = () =>
    navigator.clipboard.writeText(text).then(
      () => toast.success(t("summary.copied")),
      (e: Error) => toast.error(t("summary.copyError"), { description: e.message }),
    );
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger>
        <NotebookTextIcon aria-hidden /> {t("summary.open")}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-md">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("summary.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("summary.description")}</DialogDescription>
        </div>
        <SegmentedControl aria-label={t("summary.kind")} value={kind} onValueChange={(v) => (v === "summary" || v === "notes") && setKind(v)}>
          <SegmentedControlIndicator />
          <SegmentedControlItem value="summary">{t("summary.kind.summary")}</SegmentedControlItem>
          <SegmentedControlItem value="notes">{t("summary.kind.notes")}</SegmentedControlItem>
        </SegmentedControl>
        <SegmentedControl aria-label={t("summary.period")} value={period} onValueChange={(v) => v && setPeriod(v as SummaryPeriod)}>
          <SegmentedControlIndicator />
          {SUMMARY_PERIODS.map((p) => <SegmentedControlItem key={p} value={p}>{t(`summary.period.${p}`)}</SegmentedControlItem>)}
        </SegmentedControl>
        {projects.length > 0 && (
          <Select value={only} items={options} onValueChange={(v) => typeof v === "string" && setProject(v)}>
            <SelectTrigger aria-label={t("table.filter.project")} className="w-fit max-w-full"><SelectValue /></SelectTrigger>
            <SelectContent>{options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}</SelectContent>
          </Select>
        )}
        {query.isLoadingError && <p role="alert" className="text-failed text-sm">{query.error.message}</p>}
        <pre aria-label={t("summary.preview")} className="border-line bg-muted min-h-0 flex-1 overflow-auto rounded-lg border p-3 text-xs whitespace-pre-wrap">{ready ? text : query.isPending && t("summary.loading")}</pre>
        <div className="flex justify-end gap-2">
          <DialogClose>{t("shortcuts.close")}</DialogClose>
          <Button disabled={!ready} onClick={() => saveBlob(new Blob([text], { type: "text/markdown" }), summaryFileName(kind, new Date()))}>
            <DownloadIcon aria-hidden /> {t("export.download")}
          </Button>
          <Button className="bg-primary text-primary-fg border-primary" disabled={!ready} onClick={() => void copy()}>
            <ClipboardCopyIcon aria-hidden /> {t("summary.copy")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
