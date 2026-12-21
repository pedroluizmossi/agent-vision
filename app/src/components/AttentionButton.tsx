import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { CircleAlertIcon, CircleXIcon, EyeIcon, InboxIcon, MessageCircleQuestionIcon, ShieldAlertIcon } from "lucide-react";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import type { Task } from "@/api";
import { TaskFace } from "@/components/TaskFace";
import { cx } from "@/lib/cx";
import { useProjects, useTasks } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { useScope } from "@/lib/workspaces";

type AttentionKind = "permission" | "question" | "blocked" | "review" | "failed";

interface AttentionItem {
  task: Task;
  kind: AttentionKind;
  priority: number;
}

function classify(task: Task): AttentionItem | null {
  if (task.status === "running" && task.waiting === "permission") {
    return { task, kind: "permission", priority: 0 };
  }
  if (task.status === "blocked") {
    return { task, kind: "blocked", priority: 1 };
  }
  if (task.asking) {
    return { task, kind: "question", priority: 2 };
  }
  if (task.status === "review") {
    return { task, kind: "review", priority: 3 };
  }
  if (task.status === "failed") {
    return { task, kind: "failed", priority: 4 };
  }
  return null;
}

const KIND_STYLE: Record<AttentionKind, { icon: typeof EyeIcon; tone: string }> = {
  permission: { icon: ShieldAlertIcon, tone: "text-waiting" },
  blocked: { icon: CircleAlertIcon, tone: "text-blocked" },
  question: { icon: MessageCircleQuestionIcon, tone: "text-primary" },
  review: { icon: EyeIcon, tone: "text-primary" },
  failed: { icon: CircleXIcon, tone: "text-failed" },
};

/**
 * Inbox único de "Aguardando você" no cabeçalho: reúne pedidos de permissão, perguntas, tarefas
 * bloqueadas, revisões de worktree e falhas recentes num só popover acionável.
 */
export function AttentionButton() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const scope = useScope();
  const { data: tasks = [] } = useTasks(true, scope.param);
  const { data: projects = [] } = useProjects();

  const items = useMemo(() => {
    const out: AttentionItem[] = [];
    for (const task of tasks) {
      const item = classify(task);
      if (item) out.push(item);
    }
    out.sort((a, b) => a.priority - b.priority || Date.parse(b.task.finished_at ?? b.task.created_at) - Date.parse(a.task.finished_at ?? a.task.created_at));
    return out.slice(0, 20);
  }, [tasks]);

  const urgent = items.some((i) => i.kind === "permission" || i.kind === "blocked" || i.kind === "failed");
  const label = items.length > 0 ? t("attention.count", { count: items.length }) : t("attention.title");

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={label}
        title={label}
        className="text-muted-fg hover:text-fg relative gap-1.5 border-transparent bg-transparent px-2 shadow-none aria-expanded:bg-muted"
      >
        <InboxIcon aria-hidden className={cx("size-4", items.length > 0 && (urgent ? "text-failed" : "text-primary"))} />
        {items.length > 0 && (
          <span
            className={cx(
              "rounded-pill px-1.5 text-xs font-medium tabular-nums",
              urgent ? "bg-failed/15 text-failed" : "bg-primary/15 text-primary",
            )}
          >
            {items.length}
          </span>
        )}
      </PopoverTrigger>
      <PopoverContent className="flex w-80 max-w-[92vw] flex-col gap-2">
        <PopoverTitle>{t("attention.title")}</PopoverTitle>
        {items.length === 0 ? (
          <p className="text-muted-fg px-1 py-2 text-xs">{t("attention.empty")}</p>
        ) : (
          <ul className="divide-line/60 -mx-1 flex max-h-80 flex-col divide-y overflow-y-auto">
            {items.map(({ task, kind }) => {
              const { icon: Icon, tone } = KIND_STYLE[kind];
              const project = projectOf(task.origin_dir ?? task.cwd, projects);
              return (
                <li key={task.id}>
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      if (task.chat) {
                        void navigate({ to: "/chat/$taskId", params: { taskId: task.id } });
                      } else {
                        void navigate({ to: "/tasks/$taskId", params: { taskId: task.id } });
                      }
                    }}
                    className="hover:bg-muted flex w-full items-start gap-2 rounded-md px-2 py-2 text-start text-xs transition-colors"
                  >
                    <TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />
                    <span className="min-w-0 flex-1">
                      <span className="text-fg block truncate font-medium">{taskName(task)}</span>
                      <span className="text-muted-fg mt-0.5 flex items-center gap-1.5">
                        <Icon aria-hidden className={cx("size-3 shrink-0", tone)} />
                        <span className={cx("shrink-0 font-medium", tone)}>{t(`attention.reason.${kind}`)}</span>
                        {project && (
                          <>
                            <span aria-hidden>·</span>
                            <span className="truncate">{project.name}</span>
                          </>
                        )}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </PopoverContent>
    </Popover>
  );
}
