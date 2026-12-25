import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import type { Task, TaskEvent } from "@/api";
import { useTaskTree } from "@/lib/daemon";
import { TaskSidePanel } from "./TaskSidePanel";

export function ChatDetails({ task, messages, events, onClose }: {
  task: Task;
  messages: ReadonlyArray<UIMessage>;
  events: TaskEvent[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const tree = useTaskTree(task).data ?? [];
  return (
    <TaskSidePanel
      label={t("chat.details")}
      task={task}
      messages={messages}
      events={events}
      tree={tree}
      onClose={onClose}
    />
  );
}
