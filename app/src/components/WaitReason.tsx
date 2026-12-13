import { MenuItem } from "@ui-sdk/react/menu";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { HourglassIcon, PlayIcon, ShieldQuestionIcon } from "lucide-react";
import { api, type Task } from "@/api";
import type { WaitReason as WaitReasonKind } from "@/bindings/core";
import { dateTime, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const startNowAction = defineControl("waitReason.startNow", "wait.startNow");


type WaitingTask = Pick<Task, "status" | "waiting" | "after" | "start_at">;

/** Um texto por motivo: motivo novo no daemon é mais uma linha aqui (o tipo cobra). */
const WAIT_TEXT: Record<WaitReasonKind, (task: WaitingTask, t: TFunction) => string | null> = {
  schedule: (task, t) => (task.start_at ? t("wait.schedule", { when: dateTime(task.start_at) }) : null),
  dependency: (task, t) => (task.after ? t("wait.dependency", { id: shortId(task.after) }) : null),
  slot: (_, t) => t("wait.slot"),
  paused: (_, t) => t("wait.paused"),
  subtask: (_, t) => t("wait.subtask"),
  background: (_, t) => t("wait.background"),
  permission: (_, t) => t("wait.permission"),
};

/** Esperas de uma tarefa rodando: o segundo plano (a CLI trabalha) e a aprovação de uma ferramenta (o usuário). */
const RUNNING_WAITS: ReadonlySet<WaitReasonKind> = new Set(["background", "permission"]);

/** Por que a tarefa na fila ainda não começou (horário, tarefa anterior, vaga no projeto) ou, rodando, por que ainda
 * não terminou: um comando em segundo plano segue vivo, ou o agent espera o usuário aprovar uma ferramenta. */
export function waitText(task: WaitingTask, t: TFunction): string | null {
  const waits = task.status === "queued" || (task.status === "running" && task.waiting != null && RUNNING_WAITS.has(task.waiting));
  if (!waits || !task.waiting) return null;
  return WAIT_TEXT[task.waiting]?.(task, t) ?? null;
}

/** A tarefa está parada esperando o usuário responder um pedido de permissão (ADR 0028). */
export const waitsForYou = (task: Pick<Task, "status" | "waiting">) => task.status === "running" && task.waiting === "permission";

export function WaitReason({ task, className }: { task: WaitingTask; className?: string }) {
  const { t } = useTranslation();
  const text = waitText(task, t);
  if (!text) return null;
  if (waitsForYou(task)) {
    return (
      <span role="status" className={cx("text-waiting inline-flex items-center gap-1 text-xs font-medium", className)}>
        <ShieldQuestionIcon aria-hidden className="size-3" /> {text}
      </span>
    );
  }
  return (
    <span className={cx("text-queued inline-flex items-center gap-1 text-xs", className)}>
      <HourglassIcon aria-hidden className="size-3" /> {text}
    </span>
  );
}

/** Fura a espera de uma tarefa na fila: o daemon abre a CLI já, fora da fila do projeto. */
export function StartNowButton({ menu, task }: { menu?: boolean; task: Task }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  // Só a fila pode ser furada; o segundo plano é trabalho da CLI.
  if (task.status !== "queued" || !waitText(task, t)) return null;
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
  const startNowActionProps = startNowAction.bind(() => void start(), { disabled: busy });
  if (menu) return <MenuItem {...startNowActionProps.item}>{t("wait.startNow")}</MenuItem>;
  return (
    <Button className="h-7 px-2 text-xs" {...startNowActionProps.button} title={t("wait.startNowHint")}>
      <PlayIcon aria-hidden /> {t("wait.startNow")}
    </Button>
  );
}
