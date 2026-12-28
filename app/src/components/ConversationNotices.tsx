import { useTranslation } from "react-i18next";
import type { Task } from "@/api";
import { useDeliveries } from "@/lib/daemon";
import { deliveryReasonKey } from "@/lib/task-tree";
import { ActionButton } from "./ActionButton";
import { FailureHint } from "./FailureHint";
import { HandoffNote } from "./HandoffNote";
import { ResumeInterrupted } from "./ResumeInterrupted";
import { SubtaskTalk } from "./SubtaskTalk";
import { Watches } from "./Watches";

/** O que a conversa precisa dizer acima das mensagens; igual na tarefa e no chat. */
export function ConversationNotices({ task }: { task: Task }) {
  return (
    <>
      <HeldDelivery task={task} />
      <SubtaskTalk task={task} />
      <Watches task={task} />
      <ResumeInterrupted task={task} />
      {/* Retomada pela mesma CLI, a conversa anterior já se abre no topo das mensagens (`EarlierConversation`). */}
      {task.meta?.["handoff.agent"] !== task.agent && <HandoffNote task={task} />}
      <FailureHint task={task} />
    </>
  );
}

/** Por que a entrega está retida, e o pedido de tentar de novo. */
export function HeldDelivery({ task }: { task: Task }) {
  const { t } = useTranslation();
  const blocked = task.status === "blocked";
  const held = (useDeliveries(task.id, blocked).data ?? []).filter((delivery) => delivery.state === "held");
  const reasons = [...new Set(held.map((delivery) => {
    const key = deliveryReasonKey(delivery);
    return key ? t(key) : delivery.reason;
  }).filter(Boolean))];
  if (!blocked) return null;
  return (
    <div role="status" className="text-blocked flex flex-wrap items-center gap-2 text-sm">
      <span className="min-w-0">{reasons.length > 0 ? reasons.join(" · ") : t("task.held")}</span>
      <ActionButton id="task.retryDelivery" target={{ kind: "task", task }} />
    </div>
  );
}
