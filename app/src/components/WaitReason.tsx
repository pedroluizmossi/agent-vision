import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { HourglassIcon } from "lucide-react";
import type { Task } from "@/api";
import { dateTime, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";

/** Por que a tarefa na fila ainda não começou: horário, tarefa anterior ou vaga no projeto. */
export function waitText(task: Task, t: TFunction): string | null {
  if (task.status !== "queued" || !task.waiting) return null;
  if (task.waiting === "schedule" && task.start_at) return t("wait.schedule", { when: dateTime(task.start_at) });
  if (task.waiting === "dependency" && task.after) return t("wait.dependency", { id: shortId(task.after) });
  if (task.waiting === "slot") return t("wait.slot");
  if (task.waiting === "paused") return t("wait.paused");
  return null;
}

export function WaitReason({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  const text = waitText(task, t);
  if (!text) return null;
  return (
    <span className={cx("text-queued inline-flex items-center gap-1 text-xs", className)}>
      <HourglassIcon aria-hidden className="size-3" /> {text}
    </span>
  );
}
