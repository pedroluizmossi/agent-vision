import { useTranslation } from "react-i18next";
import { ActivityIcon } from "lucide-react";
import type { Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useRunningActivity } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { stalledFor } from "@/lib/stall";
import { cx } from "@/lib/cx";

/** Aviso numa tarefa rodando que não manda evento há mais que o limite das preferências. */
export function StallBadge({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  const threshold = Number(useUserSettings().stallMinutes);
  const watching = threshold > 0 && task.status === "running";
  const activity = useRunningActivity(watching).data;
  const now = useNow(30_000);
  const minutes = watching ? stalledFor(task, activity, threshold, now) : null;
  if (minutes == null) return null;
  return (
    <span role="status" title={t("stall.hint")} className={cx("text-failed inline-flex items-center gap-1 text-xs", className)}>
      <ActivityIcon aria-hidden className="size-3" /> {t("stall.label", { count: minutes })}
    </span>
  );
}
