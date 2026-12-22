import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { CircleAlertIcon, CircleXIcon, EyeIcon, InboxIcon, MessageCircleQuestionIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import type { Task } from "@/api";
import { AnswerQuestion } from "@/components/AnswerQuestion";
import { PermissionCard } from "@/components/PermissionCard";
import { TaskFace } from "@/components/TaskFace";
import { asksUser, questionsForUser } from "@/lib/asked-question";
import { cx } from "@/lib/cx";
import { useChats, useProjects, useTaskActivity, useTasks } from "@/lib/daemon";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { attentionTaskKey, attentionTaskStamp, isAttentionDismissed } from "@/lib/home-tasks";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { eventsToMessages, openPermission } from "@/lib/transcript";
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
  if (asksUser(task)) {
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
  permission: { icon: MessageCircleQuestionIcon, tone: "text-waiting" },
  blocked: { icon: CircleAlertIcon, tone: "text-blocked" },
  question: { icon: MessageCircleQuestionIcon, tone: "text-waiting" },
  review: { icon: EyeIcon, tone: "text-primary" },
  failed: { icon: CircleXIcon, tone: "text-failed" },
};

const when = (task: Task) => Date.parse(task.finished_at ?? task.created_at);

/**
 * Inbox único de "Aguardando você" no cabeçalho: as perguntas dos agents, que se respondem ali mesmo, as tarefas
 * bloqueadas, as revisões de worktree e as falhas recentes. Dos chats entram só as perguntas.
 */
export function AttentionButton() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const scope = useScope();
  const { data: tasks = [] } = useTasks(true, scope.param);
  const { data: chats = [] } = useChats(true, scope.param);
  const [dismissed, setDismissed] = useDismissedAttention();

  const items = useMemo(() => {
    const talking = chats.map(classify).filter((item) => item?.kind === "permission" || item?.kind === "question");
    return [...tasks.map(classify), ...talking]
      .filter((item): item is AttentionItem => !!item && !isAttentionDismissed(dismissed, attentionTaskKey(item.task.id), attentionTaskStamp(item.task)))
      .sort((a, b) => a.priority - b.priority || when(b.task) - when(a.task))
      .slice(0, 20);
  }, [tasks, chats, dismissed]);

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
      <PopoverContent className="flex w-96 max-w-[92vw] flex-col gap-2">
        <PopoverTitle>{t("attention.title")}</PopoverTitle>
        {items.length === 0 ? (
          <p className="text-muted-fg px-1 py-2 text-xs">{t("attention.empty")}</p>
        ) : (
          <ul className="divide-line/60 -mx-1 flex max-h-[70vh] flex-col divide-y overflow-y-auto">
            {items.map((item) => (
              <AttentionRow
                key={item.task.id}
                item={item}
                onOpen={() => setOpen(false)}
                onDismiss={() => setDismissed({ ...dismissed, [attentionTaskKey(item.task.id)]: attentionTaskStamp(item.task) })}
              />
            ))}
          </ul>
        )}
      </PopoverContent>
    </Popover>
  );
}

function AttentionRow({ item: { task, kind }, onOpen, onDismiss }: { item: AttentionItem; onOpen: () => void; onDismiss: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { data: projects = [] } = useProjects();
  const { icon: Icon, tone } = KIND_STYLE[kind];
  const project = projectOf(task.origin_dir ?? task.cwd, projects);
  const title = taskName(task);
  const questions = kind === "permission" || kind === "blocked" ? [] : questionsForUser(task);
  return (
    <li className="flex flex-col gap-1 py-1">
      <div className="flex items-start gap-1">
        <button
          type="button"
          aria-label={t("attention.open", { title })}
          onClick={() => {
            onOpen();
            void navigate({ to: task.chat ? "/chat/$taskId" : "/tasks/$taskId", params: { taskId: task.id } });
          }}
          className="hover:bg-muted flex min-w-0 flex-1 items-start gap-2 rounded-md px-2 py-1.5 text-start text-xs transition-colors"
        >
          <TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />
          <span className="min-w-0 flex-1">
            <span className="text-fg block truncate font-medium">{title}</span>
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
        {/* O agent parado no meio do turno espera mesmo: essa pergunta se responde ou se pula. */}
        {kind !== "permission" && (
          <Button
            aria-label={t("attention.dismiss", { title })}
            title={t("home.dismiss")}
            onClick={onDismiss}
            className="text-muted-fg hover:text-fg mt-1 h-auto shrink-0 border-transparent bg-transparent p-1 shadow-none"
          >
            <XIcon aria-hidden className="size-3.5" />
          </Button>
        )}
      </div>
      {questions.map((question) => (
        <div key={question.number ?? "end"} className="px-2 pb-1"><AnswerQuestion task={task} question={question} /></div>
      ))}
      {kind === "permission" && <div className="px-2 pb-1"><LiveQuestion task={task} /></div>}
    </li>
  );
}

/** A pergunta que o Claude Code faz no meio do turno, com o mesmo cartão da conversa. */
function LiveQuestion({ task }: { task: Task }) {
  const events = useTaskActivity(task.id, true).data;
  const entry = useMemo(() => (events ? openPermission(eventsToMessages(task, events)) : null), [events, task]);
  return entry && <PermissionCard key={entry.requestId} entry={entry} taskId={task.id} />;
}
