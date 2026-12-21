import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowRightLeftIcon } from "lucide-react";
import { AGENT_LABEL, type Task } from "@/api";
import { handoffOrigin } from "@/lib/handoff";

/** No topo de uma conversa que continua outra (ADR 0049): de qual CLI veio, com o link para a sessão de origem. */
export function HandoffNote({ task }: { task: Pick<Task, "meta"> }) {
  const { t } = useTranslation();
  const origin = handoffOrigin(task.meta);
  if (!origin) return null;
  return (
    <p role="note" className="text-muted-fg border-line flex flex-wrap items-center gap-1.5 rounded-lg border border-dashed px-3 py-2 text-xs">
      <ArrowRightLeftIcon aria-hidden className="size-3.5 shrink-0" />
      <span>{t("session.handoffFrom", { agent: AGENT_LABEL[origin.agent] })}</span>
      <Link to="/sessions/$agent/$sessionId" params={{ agent: origin.agent, sessionId: origin.sessionId }} className="underline">
        {t("session.handoffOpen")}
      </Link>
    </p>
  );
}
