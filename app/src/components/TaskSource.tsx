import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { ArrowUpIcon, LinkIcon, PencilIcon, PlusIcon, XIcon } from "lucide-react";
import type { Task } from "@/api";
import { useProjectIntegrations, useProjects, useSetTaskSource, useTaskRelated } from "@/lib/daemon";
import { useWorkIndex, workOf } from "@/lib/planned-work";
import { projectOf } from "@/lib/projects";
import { sourceItemLabel } from "@/lib/work-item-sources";
import { MAX_RELATED } from "@/lib/work-items";
import { WorkItemLink, WorkItemPicker } from "./WorkItems";
import { defineControl } from "@/lib/control-actions";

const changeAction = defineControl("taskSource.change", "taskSource.change");
const unlinkAction = defineControl("taskSource.unlink", "workItems.unlink");
const makeMainAction = defineControl("taskSource.makeMain", "taskSource.makeMain");
const removeRelatedAction = defineControl("taskSource.removeRelated", "taskSource.removeRelated");
const addRelatedAction = defineControl("taskSource.addRelated", "taskSource.addRelated");
const cancelAction = defineControl("taskSource.cancel", "projects.cancel");
const linkAction = defineControl("taskSource.link", "taskSource.link");


/** O item de origem nos detalhes da tarefa: vincular, trocar e desvincular. Na execução planejada, só mostra. */
export function TaskSource({ task }: { task: Task }) {
  const { t } = useTranslation();
  const project = projectOf(task.cwd, useProjects().data ?? []);
  const sources = useProjectIntegrations(project?.id).data ?? [];
  const planned = workOf(useWorkIndex(true), task) != null;
  const save = useSetTaskSource();
  const [picking, setPicking] = useState<"source" | "related" | null>(null);
  const relatedTask = useTaskRelated();
  const related = task.related ?? [];
  const source = task.source;
  const canAdd = project != null && sources.length > 0;
  const canPick = canAdd && !planned;
  if (!source && !canAdd && related.length === 0) return null;
  const set = (item: { provider: string; id: string } | null) =>
    save.mutateAsync({ id: task.id, item })
      .then(() => setPicking(null))
      .catch((e: Error) => toast.error(t("taskSource.error"), { description: e.message }));
  const setRelated = (item: { provider: string; id: string }, add: boolean) =>
    relatedTask.mutateAsync({ id: task.id, item, add })
      .then(() => setPicking(null))
      .catch((e: Error) => toast.error(t("taskSource.error"), { description: e.message }));
  const busy = save.isPending || relatedTask.isPending;
  const icon = "text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none";
  return (
    <div className="col-span-2 min-w-0">
      <dt className="text-muted-fg text-xs">{source ? sourceItemLabel(t, source.provider) : t("taskSource.label")}</dt>
      <dd className="mt-0.5 flex min-w-0 flex-col gap-2">
        {source && (
          <span className="flex min-w-0 items-center gap-1">
            <WorkItemLink source={source} className="flex-1" />
            {canPick && !picking && (
              <Button aria-label={t("taskSource.change")} title={t("taskSource.change")}
                {...changeAction.button(() => setPicking("source"), { disabled: busy })} className={icon}>
                <PencilIcon aria-hidden className="size-3.5" />
              </Button>
            )}
            {!planned && (
              <Button aria-label={t("workItems.unlink")} title={t("workItems.unlink")}
                {...unlinkAction.button(() => void set(null), { disabled: busy })} className={icon}>
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            )}
          </span>
        )}
        {related.length > 0 && (
          <ul aria-label={t("taskSource.related")} className="flex flex-col gap-1">
            {related.map((ref) => (
              <li key={`${ref.provider} ${ref.id}`} className="flex min-w-0 items-center gap-1">
                <WorkItemLink source={ref} className="text-muted-fg flex-1" />
                {canPick && (
                  <Button aria-label={t("taskSource.makeMain", { id: ref.id })} title={t("taskSource.makeMain", { id: ref.id })} {...makeMainAction.button(() => void set(ref), { disabled: busy })} className={icon}>
                    <ArrowUpIcon aria-hidden className="size-3.5" />
                  </Button>
                )}
                <Button aria-label={t("taskSource.removeRelated", { id: ref.id })} title={t("taskSource.removeRelated", { id: ref.id })} {...removeRelatedAction.button(() => void setRelated(ref, false), { disabled: busy })} className={icon}>
                  <XIcon aria-hidden className="size-3.5" />
                </Button>
              </li>
            ))}
          </ul>
        )}
        {source && canAdd && !picking && related.length < MAX_RELATED && (
          <Button className="self-start" {...addRelatedAction.button(() => setPicking("related"))}>
            <PlusIcon aria-hidden /> {t("taskSource.addRelated")}
          </Button>
        )}
        {canAdd && picking && (
          <>
            <WorkItemPicker projectId={project.id} value={null} onChange={(item) => item && void (picking === "source" ? set(item) : setRelated(item, true))} />
            <Button className="self-start" {...cancelAction.button(() => setPicking(null))}>{t("projects.cancel")}</Button>
          </>
        )}
        {canPick && !source && !picking && (
          <Button className="self-start" {...linkAction.button(() => setPicking("source"))}>
            <LinkIcon aria-hidden /> {t("taskSource.link")}
          </Button>
        )}
      </dd>
    </div>
  );
}
