import { TaskMenu } from "@/components/menus/TaskMenu";
import { useMemo, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Tree, TreeGroup, TreeItem, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import { AGENT_LABEL, type Task, type TaskStatus } from "@/api";
import { useNow } from "@/hooks/use-now";
import { duration, money } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { branchIds, buildTaskTree, countStatuses, type TaskTreeNode } from "@/lib/task-tree";
import { taskName } from "@/lib/task-name";
import { cx } from "@/lib/cx";
import { StatusDot } from "./StatusBadge";
import { TaskFace } from "./TaskFace";

const SUMMARY_ORDER: TaskStatus[] = ["running", "queued", "waiting", "blocked", "review", "completed", "failed", "cancelled"];
const SUMMARY_TEXT: Record<TaskStatus, string> = {
  queued: "text-queued",
  running: "text-running",
  waiting: "text-waiting",
  blocked: "text-blocked",
  review: "text-review",
  completed: "text-completed",
  failed: "text-failed",
  cancelled: "text-cancelled",
};

/** Árvore de delegação inteira a que `task` pertence: raiz, filhos e netos. */
export function TaskTree({ task, tasks }: { task: Task; tasks: Task[] }) {
  const { t } = useTranslation();
  const mode = useCostDisplay();
  const root = useMemo(() => buildTaskTree(tasks, task, mode), [tasks, task, mode]);
  const counts = useMemo(() => countStatuses(root), [root]);
  const branches = useMemo(() => branchIds(root), [root]);
  // Guarda o que o usuário recolheu, não o que está aberto: ramos que surgem ao vivo já chegam abertos.
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(() => new Set());
  const expanded = branches.filter((id) => !collapsed.has(id));

  if (!task.parent_id && root.size < 2) return null;

  return (
    <Collapsible defaultOpen>
      <CollapsibleTrigger className="h-auto border-0 bg-transparent px-0 text-sm font-medium">
        {t("task.tree", { count: root.size })}
      </CollapsibleTrigger>
      <CollapsiblePanel className="mt-2 flex flex-col gap-2">
        <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
          {SUMMARY_ORDER.filter((status) => counts[status] > 0).map((status) => (
            <span key={status} className={SUMMARY_TEXT[status]}>
              {t(`task.tree.count.${status}`, { count: counts[status] })}
            </span>
          ))}
        </p>
        <div className="border-line max-h-64 overflow-y-auto rounded-lg border p-1">
          <Tree
            aria-label={t("task.tree.label")}
            mode="none"
            current={task.id}
            expanded={expanded}
            onExpandedChange={(next) => setCollapsed(new Set(branches.filter((id) => !next.includes(id))))}
            className="max-w-none"
          >
            <TaskTreeItem node={root} currentId={task.id} />
          </Tree>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function TaskTreeItem({ node, currentId }: { node: TaskTreeNode; currentId: string }) {
  const { t } = useTranslation();
  const now = useNow();
  const { task } = node;
  const current = task.id === currentId;
  const branch = node.children.length > 0;
  const nodeCost = costText(taskParts(task), useCostDisplay());
  const branchCost = branch && node.branchCost != null ? money(node.branchCost) : null;

  const details = [
    current && t("task.tree.current"),
    task.role,
    AGENT_LABEL[task.agent],
    task.status === "failed" && task.failure && t(`failure.${task.failure}.title`),
    nodeCost,
    branchCost && t("task.tree.branchCost", { cost: branchCost }),
  ].filter(Boolean);

  return (
    <TreeItem value={task.id} label={task.role || task.prompt}>
      <TaskMenu task={task}><TreeItemLabel
        className="min-w-0 text-sm"
        title={[t(`task.status.${task.status}`), ...details, task.prompt].join(" · ")}
        render={current ? undefined : <Link to="/tasks/$taskId" params={{ taskId: task.id }} search={(s) => s} />}
      >
        {branch && (
          <TreeItemIndicator>
            <ChevronDownIcon aria-hidden />
          </TreeItemIndicator>
        )}
        <StatusDot status={task.status} />
        <span className="sr-only">{t(`task.status.${task.status}`)}: </span>
        {/* Quem fez cada parte: o rosto do bot, do preset ou da CLI (some com a preferência desligada). */}
        <TaskFace task={task} size="xs" />
        <span className={cx("min-w-0 flex-1 truncate", current && "font-medium")}>{taskName(task)}</span>
        {/* O resto está na dica e para leitores de tela: na largura do painel, só cabem estado, título e tempo. */}
        <span className="sr-only">{details.join(" · ")}</span>
        <span className="text-muted-fg shrink-0 text-xs tabular-nums">{duration(task, now)}</span>
      </TreeItemLabel></TaskMenu>
      {branch && (
        <TreeGroup>
          {node.children.map((child) => (
            <TaskTreeItem key={child.task.id} node={child} currentId={currentId} />
          ))}
        </TreeGroup>
      )}
    </TreeItem>
  );
}
