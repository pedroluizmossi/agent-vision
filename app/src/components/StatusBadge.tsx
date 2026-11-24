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
      <span
        aria-hidden
        className={cx(
          "size-2 rounded-pill",
          STATUS_BG[status],
          status === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      />
      {t(`task.status.${status}`)}
    </span>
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
