import { Badge } from "@/components/ui/badge";
import { AGENT_LABEL, STATUS_LABEL, type AgentKind, type TaskStatus } from "@/api";
import { cn } from "@/lib/utils";

const STATUS_TEXT: Record<TaskStatus, string> = {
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
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap",
        STATUS_TEXT[status],
        className,
      )}
    >
      <span
        aria-hidden
        className={cn(
          "size-2 rounded-full",
          STATUS_BG[status],
          status === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      />
      {STATUS_LABEL[status]}
    </span>
  );
}

export function AgentBadge({ agent }: { agent: AgentKind }) {
  return (
    <Badge
      variant="outline"
      className={cn(
        "border-current/40 font-medium",
        agent === "claude_code" ? "text-claude" : "text-codex",
      )}
    >
      {AGENT_LABEL[agent]}
    </Badge>
  );
}
