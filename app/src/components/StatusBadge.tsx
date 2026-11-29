import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AGENT_LABEL, type AgentKind, type TaskStatus } from "@/api";
import { AGENT_BRAND, type Brand } from "@/lib/brands";
import { cx } from "@/lib/cx";

const TEXT: Record<TaskStatus, string> = {
  queued: "text-queued",
  running: "text-running",
  completed: "text-completed",
  failed: "text-failed",
  cancelled: "text-cancelled",
};

export const STATUS_BG: Record<TaskStatus, string> = {
  queued: "bg-queued",
  running: "bg-running",
  completed: "bg-completed",
  failed: "bg-failed",
  cancelled: "bg-cancelled",
};

export function StatusBadge({ status, className }: { status: TaskStatus; className?: string }) {
  const { t } = useTranslation();
  return (
    <span
      className={cx(
        "inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap",
        TEXT[status],
        className,
      )}
    >
      <StatusDot status={status} />
      {t(`task.status.${status}`)}
    </span>
  );
}

/** Fim de tarefa: a bolinha "pula" quando o estado chega a um destes. */
const SETTLED: ReadonlySet<TaskStatus> = new Set(["completed", "failed", "cancelled"]);

/**
 * Bolinha decorativa na cor do estado: pulsa enquanto roda e dá um pulo curto quando o estado muda para
 * um fim. Na montagem não pula, só numa mudança vista por este componente. O `key` novo remonta o span e
 * reinicia a animação a cada mudança. O tamanho vem de `small`, não do `className` (o `cx` não resolve
 * conflito de classes do Tailwind).
 */
export function StatusDot({
  status,
  small = false,
  title,
  className,
}: {
  status: TaskStatus;
  small?: boolean;
  title?: string;
  className?: string;
}) {
  const [seen, setSeen] = useState(status);
  const [pops, setPops] = useState(0);
  if (seen !== status) {
    setSeen(status);
    if (SETTLED.has(status)) setPops(pops + 1);
  }
  return (
    <span
      key={pops}
      aria-hidden
      title={title}
      className={cx(
        small ? "size-1.5" : "size-2",
        "shrink-0 rounded-pill transition-colors duration-300",
        STATUS_BG[status],
        status === "running" && "animate-pulse motion-reduce:animate-none",
        pops > 0 && "av-status-pop",
        className,
      )}
    />
  );
}

export function AgentChip({ agent }: { agent: AgentKind }) {
  return (
    <span
      data-brand={AGENT_BRAND[agent]}
      className="text-brand border-brand/40 bg-brand/10 inline-flex items-center gap-1.5 rounded-pill border px-2 py-px text-xs font-medium whitespace-nowrap"
    >
      <span aria-hidden className="bg-brand size-1.5 rounded-pill" />
      {AGENT_LABEL[agent]}
    </span>
  );
}

/** Bolinha com a cor da marca; decorativa, o texto ao lado dá o nome. */
export function BrandDot({ brand, className }: { brand: Brand; className?: string }) {
  return <span aria-hidden data-brand={brand} className={cx("bg-brand inline-block size-2 shrink-0 rounded-pill", className)} />;
}
