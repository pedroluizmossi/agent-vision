import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { HourglassIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task, Watch } from "@/api";
import { useCancelWatch, useWatches } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { dateTimeShort } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { validateRootSearch } from "@/router-search";

/**
 * O que a conversa espera de tarefas que ela não delegou (`watch`, ADR 0079), de um serviço (`service_watch`, ADR 0082), dos checks de um
 * pull request ou de uma execução de workflow (ADR 0107): a tarefa pode já estar concluída, e é aqui que se vê que o agent ainda vai voltar. A subtarefa não espera nada de fora.
 */
export function Watches({ task }: { task: Task }) {
  const { t } = useTranslation();
  const watches = useWatches(task.id, !task.parent_id).data ?? [];
  const cancel = useCancelWatch(task.id);
  const open = watches.filter((watch) => watch.state !== "sending");
  if (open.length === 0) return null;
  const state = (watch: Watch) =>
    watch.state === "held" ? t("watch.held", { reason: watch.reason })
      : watch.outcome ? t("watch.ready", { outcome: t(`watch.outcome.${watch.outcome}`) })
        : t("watch.until", { time: dateTimeShort(watch.deadline) });
  const title = t(open.some((watch) => watch.service || watch.pull || watch.workflow) ? "watch.titleService" : "watch.title");
  return (
    <section aria-label={title} className="border-line bg-muted flex flex-col gap-1 rounded-md border p-2 text-sm">
      <span className="text-waiting inline-flex items-center gap-1.5 font-medium">
        <HourglassIcon aria-hidden className="size-4" /> {title}
      </span>
      <ul className="flex flex-col">
        {open.map((watch) => (
          <li key={watch.id} className="flex min-w-0 items-center gap-2">
            {watch.pull ? <a href={watch.pull} target="_blank" rel="noreferrer" onClick={(e) => { e.preventDefault(); void openExternal(watch.pull!); }} className="min-w-0 truncate">{watch.title}</a>
              : watch.workflow ? <Link to="/workflows" search={(s) => ({ ...validateRootSearch(s), tab: "runs", run: watch.target })} className="min-w-0 truncate">{watch.title}</Link>
              : watch.service || watch.outcome === "deleted" ? <span className="min-w-0 truncate">{watch.title}</span> : (
              <Link to="/tasks/$taskId" params={{ taskId: watch.target }} search={(s) => s} className="min-w-0 truncate">{watch.title}</Link>
            )}
            <span className={cx("min-w-0 flex-1 truncate text-xs", watch.state === "held" ? "text-blocked" : "text-muted-fg")} title={state(watch)}>{state(watch)}</span>
            <Button aria-label={t("watch.cancel", { title: watch.title })} title={t("watch.cancel", { title: watch.title })}
              disabled={cancel.isPending} onClick={() => cancel.mutate(watch.id)}
              className="text-muted-fg hover:text-fg h-6 shrink-0 border-transparent bg-transparent px-1 shadow-none">
              <XIcon aria-hidden className="size-3.5" />
            </Button>
          </li>
        ))}
      </ul>
      {cancel.isError && <span role="alert" className="text-failed text-xs">{t("watch.cancelError", { error: cancel.error.message })}</span>}
      <span className="text-muted-fg text-xs">{t("watch.hint")}</span>
    </section>
  );
}
