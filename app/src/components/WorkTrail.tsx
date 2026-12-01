// O item planejado (épico › feature › tarefa) junto das execuções, fora do Plano.
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { BoxIcon, BoxesIcon, ChevronRightIcon, SquareCheckIcon, type LucideIcon } from "lucide-react";
import type { PlannedWorkItem, PlannedWorkKind, PlannedWorkStatus, Task } from "@/api";
import type { BoardViewId } from "@/lib/board-view-search";
import { cx } from "@/lib/cx";
import { cardWork, trimTrail, useWorkIndex, workOf, workPath } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";

export const WORK_KIND_ICON: Record<PlannedWorkKind, LucideIcon> = {
  epic: BoxesIcon,
  feature: BoxIcon,
  task: SquareCheckIcon,
};

/** Cor do estado do item; os tokens são os do tema, como os da execução. */
export const WORK_STATUS_TEXT: Record<PlannedWorkStatus, string> = {
  open: "text-muted-fg",
  in_progress: "text-running",
  waiting: "text-queued",
  in_review: "text-primary",
  accepted: "text-completed",
};

/** Abre o item no quadro do projeto, já no detalhe. */
export function WorkLink({ item, view = "plan", className, children }: {
  item: PlannedWorkItem;
  view?: BoardViewId;
  className?: string;
  children: ReactNode;
}) {
  return (
    <Link
      to="/board/$projectId"
      params={{ projectId: item.project_id }}
      search={(s) => ({ ...s, view, item: item.id })}
      className={className}
    >
      {children}
    </Link>
  );
}

/** Caminho do item da execução no topo da tela dela; some sem item ou com a opção desligada. */
export function TaskWorkTrail({ task }: { task: Task }) {
  const { t } = useTranslation();
  const mode = useUserSettings().workTrail;
  const index = useWorkIndex(mode !== "off");
  const item = workOf(index, task);
  if (!item) return null;
  const path = trimTrail(workPath(index, item), mode);
  return (
    <nav aria-label={t("workTrail.label")} className="text-muted-fg mb-1 flex min-w-0 flex-wrap items-center gap-1 text-xs">
      {path.map((step, i) => {
        const Icon = WORK_KIND_ICON[step.kind];
        const last = i === path.length - 1;
        return (
          <span key={step.id} className="flex min-w-0 items-center gap-1">
            {i > 0 && <ChevronRightIcon aria-hidden className="size-3 shrink-0" />}
            <WorkLink item={step} className="hover:text-fg flex min-w-0 items-center gap-1 underline-offset-2 hover:underline">
              <Icon aria-hidden className="size-3 shrink-0" />
              <span className="sr-only">{t(`plannedWork.kind.${step.kind}`)}: </span>
              <span className="max-w-64 truncate" title={step.title}>{step.title}</span>
            </WorkLink>
            {last && (
              <span className={cx("ms-1 shrink-0 font-medium", WORK_STATUS_TEXT[step.status])}>
                {t(`plannedWork.status.${step.status}`)}
              </span>
            )}
          </span>
        );
      })}
      {!index.byExecution.has(task.id) && (
        <span className="ms-1">{t("workTrail.viaRoot")}</span>
      )}
    </nav>
  );
}

/**
 * Selo curto de cartão (quadro e mural): a feature da tarefa planejada, ou o próprio item. Não é
 * link, porque o cartão inteiro já leva à execução.
 */
export function TaskWorkChip({ task, className }: { task: Pick<Task, "id" | "root_id">; className?: string }) {
  const { t } = useTranslation();
  const enabled = useUserSettings().workOnCards;
  const index = useWorkIndex(enabled);
  const item = workOf(index, task);
  if (!item) return null;
  const shown = cardWork(index, item);
  const Icon = WORK_KIND_ICON[shown.kind];
  return (
    <span
      title={t("workTrail.chipTitle", { kind: t(`plannedWork.kind.${shown.kind}`), title: shown.title })}
      className={cx("text-muted-fg inline-flex min-w-0 items-center gap-1 text-xs", className)}
    >
      <Icon aria-hidden className="size-3 shrink-0" />
      <span className="sr-only">{t(`plannedWork.kind.${shown.kind}`)}: </span>
      <span className="truncate">{shown.title}</span>
    </span>
  );
}
