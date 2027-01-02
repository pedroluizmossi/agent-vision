// Painel lateral compartilhado por tarefas e chats: abas Detalhes, Linha do tempo e Comunicação,
// com a faixa de origem da tarefa, etiquetas, critérios e metadados extras de ambiente.
import { useDeferredValue, useMemo } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import type { Task, TaskEvent } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useContextAsk } from "@/lib/context-details";
import { dateTime, shortId } from "@/lib/format";
import { pluginOrigin } from "@/lib/task-origin";
import { timeoutLabel } from "@/lib/timeout";
import { CommsPanel } from "./CommsPanel";
import { DetailsPanel } from "./ConversationDetails";
import { Meta } from "./DetailMeta";
import { TaskCriteria } from "./TaskCriteria";
import { TaskDetails } from "./TaskDetails";
import { TaskLabels } from "./TaskLabels";
import { TaskPanelTabs, type TaskPanelView } from "./TaskPanelTabs";
import { TaskSource } from "./TaskSource";
import { TaskTimeline } from "./TaskTimeline";

const PANEL_VIEWS: readonly TaskPanelView[] = ["details", "timeline", "comms"];

export function TaskSidePanel({
  id,
  label,
  task,
  messages,
  events,
  tree,
  onClose,
}: {
  id?: string;
  label: string;
  task: Task;
  messages: ReadonlyArray<UIMessage>;
  events: TaskEvent[];
  tree: Task[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  // "conversation", de antes de a conversa ficar sempre no centro, vira "details".
  const [storedView, setView] = usePersistentState<TaskPanelView>("av.taskView", "details");
  useContextAsk(task.id, "panel", () => setView("details"));
  const view: TaskPanelView = PANEL_VIEWS.includes(storedView) ? storedView : "details";
  // Trocar de conversa remonta a tela inteira. A conversa aparece primeiro, e o conteúdo daqui (o pedaço mais pesado depois
  // dela) entra num render que não segura esse quadro; a moldura já ocupa o lugar, e nada muda de posição.
  const ready = useDeferredValue(true, false);
  const plugin = pluginOrigin(task.meta);
  const taskAgents = useMemo(() => new Map([...tree, task].map((other) => [other.id, other.agent])), [tree, task]);

  return (
    <DetailsPanel
      id={id}
      label={label}
      width={view === "details" ? undefined : "w-[min(36rem,100%)] lg:w-[28rem] xl:w-[34rem]"}
      onClose={onClose}
      selector={<TaskPanelTabs view={view} onChange={setView} />}
    >
      <h2 className="sr-only">{t(view === "details" ? "task.details" : `task.view.${view}`)}</h2>
      {!ready ? null : view === "comms" ? (
        <div className="px-4 py-4"><CommsPanel node={{ kind: "task", id: task.id }} taskAgents={taskAgents} tasks={tree} /></div>
      ) : view === "timeline" ? (
        <div className="px-4 py-4"><TaskTimeline task={task} events={events} /></div>
      ) : (
        <>
          {/* De onde veio; quem fez está na linha de baixo e no cabeçalho. */}
          {(task.role || task.retry_of || task.parent_id) && <div className="px-4 pt-4">
            <div className="text-muted-fg flex flex-wrap items-center gap-2 text-sm">
              {task.role && (
                <span className="capitalize">
                  <span className="sr-only">{t("task.role")}: </span>
                  {task.role}
                </span>
              )}
              {task.retry_of && (
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.retry_of }}
                  search={(s) => s}
                  className="text-primary text-xs underline-offset-2 hover:underline"
                >
                  {t("task.retryOf", { id: shortId(task.retry_of) })}
                </Link>
              )}
              {task.parent_id && (
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.parent_id }}
                  search={(s) => s}
                  className="text-primary text-xs underline-offset-2 hover:underline"
                >
                  {t("task.delegatedBy", { id: shortId(task.parent_id) })}
                </Link>
              )}
            </div>
          </div>}
          <TaskDetails task={task} messages={messages} tree={tree} environment={
            <>
              {plugin && <Meta label={t("task.createdBy")} value={t("task.createdByPlugin", { id: plugin })} wide />}
              <TaskSource key={task.id} task={task} />
              {task.timeout_secs ? (
                <Meta label={t("task.timeout")} value={task.timeout_secs % 60 === 0 ? timeoutLabel(task.timeout_secs / 60, t) : t("timeout.seconds", { count: task.timeout_secs })} />
              ) : null}
              {task.terminal && <Meta label={t("task.terminalOrigin")} value={task.terminal.client} />}
              {(task.auto_retry ?? 0) > 0 && (
                <Meta label={t("task.autoRetry")} value={t("task.autoRetryLeft", { count: task.auto_retry })} />
              )}
              {task.start_at && (
                <Meta
                  label={t("task.scheduledFor")}
                  value={t(task.repeat_daily ? "task.scheduledDaily" : "task.scheduledOnce", { when: dateTime(task.start_at) })}
                  wide
                />
              )}
              {task.after && (
                <div className="min-w-0">
                  <dt className="text-muted-fg text-xs">{t("task.after")}</dt>
                  <dd className="mt-0.5 truncate text-sm">
                    <Link to="/tasks/$taskId" params={{ taskId: task.after }} search={(s) => s} className="font-mono text-xs">
                      {shortId(task.after)}
                    </Link>
                    {task.status === "queued" && <span className="text-muted-fg ms-2 text-xs">{t("task.afterWaiting")}</span>}
                  </dd>
                </div>
              )}
            </>
          }>
            <TaskLabels task={task} />
            <TaskCriteria task={task} />
          </TaskDetails>
        </>
      )}
    </DetailsPanel>
  );
}
