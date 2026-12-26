import { useTranslation } from "react-i18next";
import { useTask, useTaskEvents } from "@/lib/daemon";
import type { SubagentRoute } from "./SubagentScope";
import { TaskView } from "./TaskView";

/** A tela de uma conversa, seja tarefa ou chat, pelo id: carrega e mostra. */
export function ConversationScreen({ taskId, subagent }: { taskId: string; subagent?: SubagentRoute }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  const events = useTaskEvents(taskId);
  if (task.isPending || (task.data && events.isPending)) return null;
  if (!task.data) return <p role="status" className="text-muted-fg p-8 text-center text-sm">{t("router.taskNotFound")}</p>;
  return <TaskView key={taskId} task={task.data} events={events.data ?? []} subagent={subagent} />;
}
