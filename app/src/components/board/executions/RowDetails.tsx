import { taskRequest } from "@/lib/task-name";
import { panelsAsText } from "@/lib/agent-panel-text";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { PlannedWorkItem, PlannedWorkLink, Task } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { WorkItemLink } from "@/components/WorkItems";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { dateTime } from "@/lib/format";
import { RowItem } from "./RowItem";
import { RowNow } from "./RowNow";
import { RowTime } from "./RowTime";

/** Tudo o que a linha abrevia ou esconde em largura menor. */
export function RowDetails({
  task,
  model,
  project,
  work,
  onItem,
}: {
  task: Task;
  model: string;
  project: string | undefined;
  /** Ausente quando a configuração esconde o planejamento. */
  work: { item: PlannedWorkItem | undefined; feature: string | undefined; link: PlannedWorkLink | undefined } | undefined;
  onItem: (id: string) => void;
}) {
  const { t } = useTranslation();
  const price = costText(taskParts(task), useCostDisplay());
  const { worktree } = task;
  const long = "max-h-48 overflow-y-auto whitespace-pre-wrap break-words";
  return (
    <dl className="border-line bg-muted/40 grid grid-cols-1 gap-x-6 gap-y-2 border-t px-3 py-2 text-xs @2xl:grid-cols-2 @5xl:grid-cols-4">
      <Field label={t("executions.prompt")} wide><p className={long}>{taskRequest(task)}</p></Field>
      {task.summary && <Field label={t("executions.summary")} wide><p className={long}>{panelsAsText(task.summary)}</p></Field>}
      <Field label={t("executions.col.agent")}><AgentChip agent={task.agent} /></Field>
      {model && <Field label={t("board.model")}>{model}</Field>}
      {project && <Field label={t("executions.col.project")}>{project}</Field>}
      {work && <Field label={t("executions.col.item")}><RowItem task={task} {...work} onItem={onItem} /></Field>}
      {task.source && <Field label={t("executions.source")}><WorkItemLink source={task.source} /></Field>}
      {worktree?.state === "active" && (
        <Field label={t("board.worktree")}><span className="font-mono break-all">{worktree.branch}</span></Field>
      )}
      <Field label={t("executions.col.now")}><RowNow task={task} /></Field>
      <Field label={t("executions.col.time")}><RowTime task={task} /></Field>
      {price && <Field label={t("executions.col.cost")}><span className="tabular-nums">{price}</span></Field>}
      <Field label={t("executions.created")}>{dateTime(task.created_at)}</Field>
    </dl>
  );
}

function Field({ label, wide = false, children }: { label: string; wide?: boolean; children: ReactNode }) {
  return (
    <div className={wide ? "min-w-0 @2xl:col-span-2" : "min-w-0"}>
      <dt className="text-muted-fg">{label}</dt>
      <dd className="min-w-0">{children}</dd>
    </div>
  );
}
