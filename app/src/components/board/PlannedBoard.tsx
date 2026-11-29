// O quadro do planejamento: tarefas, features ou épicos nas colunas do estado do item (ADR 0016).
// O estado é do daemon; o cartão só leva ao item no backlog, onde ficam aceite e delegação.
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { ListChecksIcon } from "lucide-react";
import type { PlannedWorkItem, PlannedWorkKind, Project } from "@/api";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { useProjects } from "@/lib/daemon";
import { WORK_COLUMNS, WORK_KINDS, childProgress, plannedColumns, useWorkIndex, type WorkIndex } from "@/lib/planned-work";
import { WORK_KIND_ICON, WORK_STATUS_TEXT, WorkLink } from "../WorkTrail";

const COLUMN_DOT: Record<(typeof WORK_COLUMNS)[number], string> = {
  open: "bg-muted-fg",
  in_progress: "bg-running",
  waiting: "bg-queued",
  in_review: "bg-primary",
  accepted: "bg-completed",
};

export function PlannedBoard({
  projectId,
  q,
  kind,
  onKindChange,
  className,
}: {
  projectId?: string;
  q?: string;
  kind: PlannedWorkKind;
  onKindChange: (kind: PlannedWorkKind) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  const index = useWorkIndex(true);
  const projects = useProjects().data ?? [];
  const columns = plannedColumns(index.items, { kind, projectId, q });
  const empty = WORK_COLUMNS.every((status) => columns[status].length === 0);
  return (
    <div className={cx("flex min-h-0 flex-1 flex-col gap-3", className)}>
      <div className="flex flex-wrap items-center gap-3">
        <SegmentedControl
          aria-label={t("board.planned.level")}
          value={kind}
          onValueChange={(value) => {
            const next = WORK_KINDS.find((k) => k === value);
            if (next) onKindChange(next);
          }}
        >
          <SegmentedControlIndicator />
          {[...WORK_KINDS].reverse().map((k) => (
            <SegmentedControlItem key={k} value={k}>{t(`board.planned.kind.${k}`)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
        {empty && (
          <p className="text-muted-fg text-sm">
            {t(q ? "board.planned.noMatch" : "board.planned.empty")}{" "}
            {projectId && !q && (
              <Link to="/projects/$projectId/backlog" params={{ projectId }} search={(s) => s} className="text-primary underline-offset-2 hover:underline">
                {t("board.planned.openBacklog")}
              </Link>
            )}
          </p>
        )}
      </div>
      <div className="flex min-h-0 flex-1 gap-3 overflow-x-auto pb-1">
        {WORK_COLUMNS.map((status) => {
          const name = t(`plannedWork.status.${status}`);
          return (
            <section key={status} aria-label={name} className="border-line bg-muted/40 flex min-h-0 min-w-56 flex-1 flex-col rounded-xl border">
              <h2 className="flex items-center gap-2 px-3 pt-2 pb-1 text-sm font-semibold">
                <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", COLUMN_DOT[status])} />
                <span className="truncate">{name}</span>
                <span className="text-muted-fg ms-auto text-xs font-normal tabular-nums">{count(columns[status].length)}</span>
              </h2>
              <ul aria-label={name} className="m-1 flex min-h-24 flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1">
                {columns[status].length === 0 && <li className="text-muted-fg p-2 text-xs">{t("board.empty")}</li>}
                {columns[status].map((item) => (
                  <li key={item.id}>
                    <PlannedCard item={item} index={index} project={projectId ? undefined : projects.find((p) => p.id === item.project_id)} />
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
    </div>
  );
}

function PlannedCard({ item, index, project }: { item: PlannedWorkItem; index: WorkIndex; project?: Project }) {
  const { t } = useTranslation();
  const Icon = WORK_KIND_ICON[item.kind];
  const parent = item.parent_id ? index.byId.get(item.parent_id) : undefined;
  const ParentIcon = parent ? WORK_KIND_ICON[parent.kind] : undefined;
  const progress = item.kind === "task" ? undefined : childProgress(index.items, item.id);
  return (
    <WorkLink
      item={item}
      className="border-line bg-bg hover:border-primary flex flex-col gap-1.5 rounded-lg border px-2.5 py-2 text-left no-underline"
    >
      <span className="flex items-start gap-2">
        <Icon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0" />
        <span className="sr-only">{t(`plannedWork.kind.${item.kind}`)}: </span>
        <span className="line-clamp-2 min-w-0 flex-1 text-sm leading-snug font-medium">{item.title}</span>
      </span>
      {parent && ParentIcon && (
        <span className="text-muted-fg flex min-w-0 items-center gap-1 text-xs">
          <ParentIcon aria-hidden className="size-3 shrink-0" />
          <span className="sr-only">{t(`plannedWork.kind.${parent.kind}`)}: </span>
          <span className="truncate">{parent.title}</span>
        </span>
      )}
      {item.note && item.status === "waiting" && (
        <span className={cx("line-clamp-2 text-xs", WORK_STATUS_TEXT.waiting)}>{item.note}</span>
      )}
      <span className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
        {project && <span className="min-w-0 truncate">{project.name}</span>}
        {item.criteria.length > 0 && (
          <span className="inline-flex items-center gap-1">
            <ListChecksIcon aria-hidden className="size-3" />
            {t("board.planned.criteria", { count: item.criteria.length })}
          </span>
        )}
        {progress && progress.total > 0 && (
          <span className="tabular-nums">{t("board.planned.progress", { accepted: progress.accepted, total: progress.total })}</span>
        )}
        {item.execution_id && item.status !== "accepted" && <span>{t("board.planned.hasExecution")}</span>}
      </span>
    </WorkLink>
  );
}
