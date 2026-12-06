import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import type { Task } from "@/api";
import { useTaskTree } from "@/lib/daemon";
import { DetailsPanel } from "./ConversationDetails";
import { TaskDetails } from "./TaskDetails";

export function ChatDetails({ task, messages, onClose }: { task: Task; messages: ReadonlyArray<UIMessage>; onClose: () => void }) {
  const { t } = useTranslation();
  const tree = useTaskTree(task).data ?? [];
  return (
    <DetailsPanel label={t("chat.details")} onClose={onClose}>
      <TaskDetails task={task} messages={messages} tree={tree} />
    </DetailsPanel>
  );
}
