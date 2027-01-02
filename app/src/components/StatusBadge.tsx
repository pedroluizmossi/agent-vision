import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MinusIcon, XIcon, type LucideIcon, CircleAlertIcon } from "lucide-react";
import { AGENT_LABEL, isSettled, type AgentKind, type TaskStatus } from "@/api";
import { AGENT_BRAND, type Brand } from "@/lib/brands";
import { cx } from "@/lib/cx";

export const STATUS_TEXT: Record<TaskStatus, string> = {
  queued: "text-queued",
  running: "text-running",
  waiting: "text-waiting",
  blocked: "text-blocked",
  review: "text-review",
  completed: "text-completed",
  failed: "text-failed",
  cancelled: "text-cancelled",
};

export const STATUS_BG: Record<TaskStatus, string> = {
  queued: "bg-queued",
  running: "bg-running",
  waiting: "bg-waiting",
  blocked: "bg-blocked",
  review: "bg-review",
  completed: "bg-completed",
  failed: "bg-failed",
  cancelled: "bg-cancelled",
};

/** A cor do estado fora das classes (SVG, `style`). Os nomes ficam por extenso porque o Tailwind só gera a variável que encontra escrita. */
export const STATUS_COLOR: Record<TaskStatus, string> = {
  queued: "var(--color-queued)",
  running: "var(--color-running)",
  waiting: "var(--color-waiting)",
  blocked: "var(--color-blocked)",
  review: "var(--color-review)",
  completed: "var(--color-completed)",
  failed: "var(--color-failed)",
  cancelled: "var(--color-cancelled)",
};

/** A forma muda com o estado, para não depender só da cor; o texto do estado vem sempre junto. */
const DOT_ICON: Partial<Record<TaskStatus, LucideIcon>> = { blocked: CircleAlertIcon, failed: XIcon, cancelled: MinusIcon };
const DOT_SHAPE: Partial<Record<TaskStatus, string>> = {
  running: "bg-current",
  completed: "bg-current",
  queued: "border border-current",
  waiting: "border-2 border-current",
  review: "border border-current",
};

/**
 * Estado com bolinha e nome. Quando o estado muda depois de montado, o nome remonta com `av-status-flip`, que os
 * temas podem animar (o Metrô vira a palheta de um painel de partidas); na montagem não anima.
 */
export function StatusBadge({ status, label, className }: { status: TaskStatus; /** No lugar do nome do estado. */ label?: string; className?: string }) {
  const { t } = useTranslation();
  const [seen, setSeen] = useState(status);
  const [flips, setFlips] = useState(0);
  if (seen !== status) {
    setSeen(status);
    setFlips(flips + 1);
  }
  return (
    <span
      className={cx(
        "inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap",
        STATUS_TEXT[status],
        className,
      )}
    >
      <StatusDot status={status} />
      <span key={flips} className={flips > 0 ? "av-status-flip" : undefined}>{label ?? t(`task.status.${status}`)}</span>
    </span>
  );
}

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
    if (isSettled(status)) setPops(pops + 1);
  }
  const Icon = DOT_ICON[status];
  return (
    <span
      key={pops}
      aria-hidden
      title={title}
      data-status={status}
      className={cx(
        small ? "size-1.5" : "size-2",
        "inline-flex shrink-0 items-center justify-center transition-colors duration-300",
        STATUS_TEXT[status],
        Icon ? "overflow-visible" : cx("rounded-pill", DOT_SHAPE[status]),
        status === "running" && "animate-pulse motion-reduce:animate-none",
        pops > 0 && "av-status-pop",
        className,
      )}
    >
      {Icon && <Icon strokeWidth={3.5} className={cx("shrink-0", small ? "size-2" : "size-3")} />}
      {status === "review" && <span className={cx("rounded-pill bg-current", small ? "size-0.5" : "size-1")} />}
    </span>
  );
}

export function AgentChip({ agent, icon }: { agent: AgentKind; icon?: ReactNode }) {
  return (
    <span
      data-brand={AGENT_BRAND[agent]}
      className="text-brand border-brand/40 bg-brand/10 inline-flex items-center gap-1.5 rounded-pill border px-2 py-px text-xs font-medium whitespace-nowrap"
    >
      {icon ?? <span aria-hidden className="bg-brand size-1.5 rounded-pill" />}
      {AGENT_LABEL[agent]}
    </span>
  );
}

/** Bolinha com a cor da marca; decorativa, o texto ao lado dá o nome. */
export function BrandDot({ brand, className }: { brand: Brand; className?: string }) {
  return <span aria-hidden data-brand={brand} className={cx("bg-brand inline-block size-2 shrink-0 rounded-pill", className)} />;
}
