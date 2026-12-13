import { memo, useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { ChevronRightIcon, PlusIcon } from "lucide-react";
import { api, type PlannedWorkItem, type PlannedWorkLink } from "@/api";
import { AgentChip, StatusBadge } from "@/components/StatusBadge";
import { WORK_STATUS_TEXT } from "@/components/WorkTrail";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { count } from "@/lib/format";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { ATTENTION_STATUSES, pendingDependencies, saveWork, workProgress, type WorkIndex, type WorkTreeNode } from "@/lib/planned-work";
import { itemNumber } from "@/lib/work-item-sources";
import { WorkActions, WorkMenu } from "./WorkActions";
import { defineControl } from "@/lib/control-actions";

const expandAction = defineControl("planRow.expand", "contextMenu.actions");
const openAction = defineControl("planRow.open", "contextMenu.actions");
const openExternalAction = defineControl("planRow.openExternal", "boardPlan.openExternal");
const cancelAction = defineControl("planRow.cancel", "projects.cancel");
const addTaskToAction = defineControl("planRow.addTaskTo", "boardPlan.addTaskTo");


export interface PlanRowContext {
  index: WorkIndex;
  itemId?: string;
  /** Nome do projeto, só quando a árvore mistura projetos. */
  projectName: (id: string) => string | undefined;
  isOpen: (id: string) => boolean;
  /** Ausente durante a busca, quando todos os ramos ficam abertos. */
  toggle?: (id: string) => void;
  onItem: (id: string | null) => void;
}

const INDENT = ["ps-1", "ps-7", "ps-13"] as const;

export function PlanRow({ node, level, context }: { node: WorkTreeNode; level: number; context: PlanRowContext }) {
  const { t } = useTranslation();
  const { item, children } = node;
  const { index, itemId, isOpen, toggle, onItem } = context;
  const addsTask = item.kind === "feature" && item.status !== "accepted";
  const branch = children.length > 0 || addsTask;
  const open = branch && isOpen(item.id);
  // Os filhos são do mesmo projeto: o nome só na raiz.
  const project = level === 0 ? context.projectName(item.project_id) : undefined;
  const link = index.links.get(item.id);
  const dependencies = item.status === "accepted" ? [] : pendingDependencies(item, index.byId);
  const depends = dependencies.map(({ id, work }) => work?.title ?? t("plannedWork.unavailableDependency", { id })).join(", ");
  const listId = `plan-${item.id}`;
  return (
    <li>
      <WorkMenu item={item} index={index} onItem={onItem}><div
        // O clique no espaço vazio da linha também abre; o teclado usa o botão do título.
        onClick={(event) => {
          const target = event.target as HTMLElement;
          if (event.currentTarget.contains(target) && !target.closest("button, a, input, [role=dialog], dialog")) onItem(item.id);
        }}
        className={cx(
          "border-line hover:bg-muted/60 flex min-h-9 cursor-pointer flex-wrap items-center gap-x-2 gap-y-1 border-b py-1 pe-2",
          INDENT[level] ?? INDENT[2],
          item.id === itemId ? "bg-muted" : item.kind === "epic" && "bg-muted/40",
        )}
      >
        {branch ? (
          <button
            type="button"
            aria-label={t(open ? "boardPlan.collapse" : "boardPlan.expand", { title: item.title })}
            aria-expanded={open}
            aria-controls={open ? listId : undefined}
            {...expandAction.button(() => toggle?.(item.id), { disabled: !toggle })}
            className="text-muted-fg hover:text-fg flex size-5 shrink-0 items-center justify-center"
          >
            <ChevronRightIcon aria-hidden className={cx("size-3.5", open && "rotate-90")} />
          </button>
        ) : <span aria-hidden className="size-5 shrink-0" />}
        <span className="text-muted-fg w-13 shrink-0 text-xs">{t(`boardPlan.kind.${item.kind}`)}</span>
        <button
          type="button"
          data-work-item={item.id}
          data-parent={item.parent_id ?? undefined}
          data-branch={branch ? (open ? "open" : "closed") : undefined}
          aria-current={item.id === itemId ? "true" : undefined}
          title={item.title}
          {...openAction.button(() => onItem(item.id))}
          className="min-w-32 truncate text-start text-sm font-medium"
        >
          {item.title}
        </button>
        {project && <span className="text-muted-fg max-w-48 truncate text-xs" title={project}>{project}</span>}
        {link && <ExternalRef link={link} />}
        {depends && (
          <span className="text-muted-fg max-w-72 truncate text-xs" title={depends}>{t("boardPlan.dependsOn", { items: depends })}</span>
        )}
        <span className="ms-auto flex flex-wrap items-center justify-end gap-x-2 gap-y-1">
          {item.status !== "accepted" && item.execution_id && <CurrentExecution id={item.execution_id} coordinates={item.kind !== "task"} />}
          {item.kind !== "task" && <RowProgress item={item} index={index} />}
          <RowStatus item={item} />
          <WorkActions item={item} index={index} onItem={onItem} />
        </span>
      </div></WorkMenu>
      {open && (
        <ul id={listId} aria-label={t("boardPlan.childrenOf", { title: item.title })}>
          {children.map((child) => <PlanRow key={child.item.id} node={child} level={level + 1} context={context} />)}
          {addsTask && <li><AddTask feature={item} level={level + 1} /></li>}
        </ul>
      )}
    </li>
  );
}

function ExternalRef({ link }: { link: PlannedWorkLink }) {
  const { t } = useTranslation();
  const number = itemNumber(link.provider, link.item);
  const url = externalHttpsUrl(link.url);
  if (!url) return <span className="text-muted-fg text-xs">{number}</span>;
  return (
    <button
      type="button"
      aria-label={t("boardPlan.openExternal", { number })}
      className="text-primary shrink-0 text-xs underline-offset-2 hover:underline"
      {...openExternalAction.button(() => {
        void openExternal(url.href).catch((error: Error) => toast.error(t("workItems.openError"), { description: error.message }));
      })}
    >
      {number}
    </button>
  );
}

const CurrentExecution = memo(function CurrentExecution({ id, coordinates }: { id: string; coordinates: boolean }) {
  const { t } = useTranslation();
  const { data: task } = useTask(id);
  if (!task) return null;
  return (
    <Link to="/tasks/$taskId" params={{ taskId: id }} title={t("plannedWork.viewExecution")}
      className="flex items-center gap-1.5 no-underline hover:underline">
      <AgentChip agent={task.agent} />
      {coordinates && <span className="text-muted-fg text-xs">{t("boardPlan.coordinator")}</span>}
      <StatusBadge status={task.status} />
    </Link>
  );
});

function RowProgress({ item, index }: { item: PlannedWorkItem; index: WorkIndex }) {
  const { t } = useTranslation();
  const { accepted, total } = workProgress(index.items, item);
  if (total === 0) return null;
  return (
    <span className="text-muted-fg flex items-center gap-2 text-xs tabular-nums">
      <span aria-hidden className="bg-muted h-1 w-20 overflow-hidden rounded-pill">
        <span className="av-bar bg-completed block h-full" style={{ width: `${(accepted / total) * 100}%` }} />
      </span>
      {t("boardPlan.progress", { accepted: count(accepted), total: count(total) })}
    </span>
  );
}

/** "Esperando você" junta espera e revisão; o estado exato fica no título. */
function RowStatus({ item }: { item: PlannedWorkItem }) {
  const { t } = useTranslation();
  const exact = t(`plannedWork.status.${item.status}`);
  const waits = ATTENTION_STATUSES.includes(item.status);
  return (
    <span title={exact} className={cx("flex items-center gap-1.5 text-xs font-medium whitespace-nowrap", WORK_STATUS_TEXT[item.status])}>
      <span aria-hidden className="size-2 rounded-pill bg-current" />
      {waits ? t("boardPlan.waitingYou") : exact}
    </span>
  );
}

/** "+ tarefa": só o título; o resto se preenche depois no detalhe. Fica aberto para criar várias. */
function AddTask({ feature, level }: { feature: PlannedWorkItem; level: number }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const trigger = useRef<HTMLButtonElement>(null);
  const create = useMutation({
    mutationFn: (value: string) => api.createPlannedWork(feature.project_id, { kind: "task", title: value, parent_id: feature.id }),
    onSuccess: (item) => {
      setTitle("");
      return saveWork(client, item);
    },
  });
  const close = () => {
    setOpen(false);
    create.reset();
    setTimeout(() => trigger.current?.focus(), 0);
  };
  return (
    <div className={cx("border-line border-b py-1 pe-2", INDENT[level] ?? INDENT[2])}>
      {open ? (
        <form
          className="flex flex-wrap items-center gap-2 ps-7"
          onSubmit={(event) => {
            event.preventDefault();
            if (title.trim() && !create.isPending) create.mutate(title.trim());
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape") close();
          }}
        >
          <Input autoFocus value={title} onValueChange={setTitle} className="min-w-48 flex-1"
            aria-label={t("boardPlan.newTaskTitle", { title: feature.title })} placeholder={t("plannedWork.itemTitle")} />
          <Button type="submit" disabled={!title.trim() || create.isPending}>{t("boardPlan.add")}</Button>
          <Button data-variant="ghost" {...cancelAction.button(close)}>{t("projects.cancel")}</Button>
          {create.isError && <p role="alert" className="text-failed w-full text-sm">{create.error.message}</p>}
        </form>
      ) : (
        <button ref={trigger} type="button" {...addTaskToAction.button(() => setOpen(true))} aria-label={t("boardPlan.addTaskTo", { title: feature.title })}
          className="text-muted-fg hover:text-fg ms-7 flex items-center gap-1 text-xs">
          <PlusIcon aria-hidden className="size-3.5" /> <span>{t("boardPlan.addTask")}</span>
        </button>
      )}
    </div>
  );
}
