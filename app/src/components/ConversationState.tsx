// O estado da conversa no cabeçalho e nos detalhes. É o da tarefa, menos onde ele diria que o trabalho acabou sem ter
// acabado (ADR 0076): o Assistente com orquestrações abertas e a orquestração direta com o plano por aprovar ou em andamento.
import { useTranslation } from "react-i18next";
import { NetworkIcon } from "lucide-react";
import { isSettled, succeeded, type Task } from "@/api";
import { awaitsPlan, isDirectOrchestration } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import type { LedOrchestration } from "@/lib/led-orchestrations";
import { useWorkOverview } from "@/lib/planned-work";
import { StatusBadge } from "./StatusBadge";

export function ConversationState({ task, led, quiet = false, className }: {
  task: Task;
  led: LedOrchestration[];
  /** Não mostra o "concluída" de quem só espera a próxima mensagem. */
  quiet?: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  // Depois da aprovação, a direta coordena ela mesma: entre um turno e outro, o plano segue em andamento.
  const items = useWorkOverview(isDirectOrchestration(task)).data?.items ?? [];
  const coordinating = isDirectOrchestration(task) && items.some((item) => item.execution_id === task.id && item.status === "in_progress");
  const open = coordinating ? 1 : led.filter((one) => one.open).length;
  const done = succeeded(task.status);
  if (done && awaitsPlan(task)) {
    return <Note className={cx("text-waiting", className)}>{t("orch.noPlan")}</Note>;
  }
  return (
    <>
      {!(done && open > 0) && !(quiet && task.status === "completed") && <StatusBadge status={task.status} className={className} />}
      {open > 0 && isSettled(task.status) && (
        <Note className={cx("text-running", className)}>{t("orch.led.open", { count: open, formatted: count(open) })}</Note>
      )}
    </>
  );
}

function Note({ className, children }: { className: string; children: string }) {
  return (
    <span className={cx("inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap", className)}>
      <NetworkIcon aria-hidden className="size-3.5 shrink-0" />
      {children}
    </span>
  );
}
