import { useTranslation } from "react-i18next";
import { HistoryIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { handoffOrigin } from "@/lib/handoff";
import { useEarlierConversation } from "@/lib/sessions";
import { TaskFileLinks } from "./FileLinks";
import { Transcript } from "./Transcript";

/** No alto de uma conversa que começou numa sessão local: as mensagens de antes dela, lidas da sessão a pedido. */
export function EarlierConversation({ task, open, onOpenChange }: {
  task: Task;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const origin = handoffOrigin(task.meta);
  const earlier = useEarlierConversation(origin, task.created_at, open);
  if (!origin) return null;
  return (
    <>
      <div className="flex flex-wrap items-center justify-center gap-3">
        <Button aria-expanded={open} disabled={open && earlier.isPending} onClick={() => onOpenChange(!open)} className="text-muted-fg text-xs">
          <HistoryIcon aria-hidden className="size-3.5" />
          {t(open ? (earlier.isPending ? "session.conversationLoading" : "session.hideEarlier") : "session.showEarlier")}
        </Button>
        {open && earlier.isError && <p role="alert" className="text-failed text-sm">{t("session.conversationError")}</p>}
      </div>
      {open && earlier.data && (
        <section aria-label={t("session.earlier")} className="border-line flex flex-col gap-4 border-b pb-4">
          {earlier.data.length > 0
            ? <TaskFileLinks task={task}><Transcript messages={earlier.data} running={false} animateNew={false} roots={[task.cwd]} /></TaskFileLinks>
            : <p className="text-muted-fg text-center text-sm">{t("session.empty")}</p>}
        </section>
      )}
    </>
  );
}
