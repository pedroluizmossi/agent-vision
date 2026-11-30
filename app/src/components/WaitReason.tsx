import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { HourglassIcon, PlayIcon } from "lucide-react";
import { api, type Task } from "@/api";
import type { WaitReason as WaitReasonKind } from "@/bindings/core";
import { dateTime, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";

/** Um texto por motivo: motivo novo no daemon é mais uma linha aqui (o tipo cobra). */
const WAIT_TEXT: Record<WaitReasonKind, (task: Task, t: TFunction) => string | null> = {
  schedule: (task, t) => (task.start_at ? t("wait.schedule", { when: dateTime(task.start_at) }) : null),
  dependency: (task, t) => (task.after ? t("wait.dependency", { id: shortId(task.after) }) : null),
  slot: (_, t) => t("wait.slot"),
  paused: (_, t) => t("wait.paused"),
  subtask: (_, t) => t("wait.subtask"),
};

/** Por que a tarefa na fila ainda não começou: horário, tarefa anterior ou vaga no projeto. */
export function waitText(task: Task, t: TFunction): string | null {
  if (task.status !== "queued" || !task.waiting) return null;
  return WAIT_TEXT[task.waiting]?.(task, t) ?? null;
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

/** Fura a espera de uma tarefa na fila: o daemon abre a CLI já, fora da fila do projeto. */
export function StartNowButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  if (!waitText(task, t)) return null;
  const start = async () => {
    setBusy(true);
    try {
      await api.startNow(task.id);
      toast.success(t("wait.startedNow"));
    } catch (e) {
      toast.error(t("wait.startNowError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button className="h-7 px-2 text-xs" disabled={busy} onClick={() => void start()} title={t("wait.startNowHint")}>
      <PlayIcon aria-hidden /> {t("wait.startNow")}
    </Button>
  );
}
