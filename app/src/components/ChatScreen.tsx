// O chat como tela principal: começar uma conversa (`#/chat`) e continuar uma (`#/chat/<id>`). É o mesmo chat do
// painel inferior, com a largura toda; o painel continua servindo às conversas laterais.
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { useTask } from "@/lib/daemon";
import { useChatDetailsOpen } from "@/lib/layout";
import { ChatDetails } from "./ChatDetails";
import { ChatView } from "./ChatView";
import { NewChatForm } from "./NewChatForm";

export function NewChatScreen({ projectId }: { projectId?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  return (
    <section aria-label={t("chat.screen")} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto overscroll-y-contain">
      <NewChatForm
        projectId={projectId}
        className="my-auto p-4 md:p-8"
        heading={
          <header className="mb-2 flex flex-col items-center gap-1 text-center">
            <h1 className="text-xl font-semibold">{t("chat.newTitle")}</h1>
            <p className="text-muted-fg text-sm">{t("chat.newHint")}</p>
          </header>
        }
        onStarted={(task) => void navigate({ to: "/chat/$taskId", params: { taskId: task.id }, search: (s) => s })}
      />
    </section>
  );
}

export function ChatScreen({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const task = useTask(taskId);
  const [open, setOpen] = useChatDetailsOpen();
  if (task.isPending) return null;
  if (!task.data) return <p role="status" className="text-muted-fg p-8 text-center text-sm">{t("panel.chatGone")}</p>;
  return (
    <section aria-label={t("chat.screen")} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <ChatView
        task={task.data}
        details={{
          open,
          toggle: () => setOpen(!open),
          render: (messages) => <ChatDetails task={task.data!} messages={messages} onClose={() => setOpen(false)} />,
        }}
      />
    </section>
  );
}
