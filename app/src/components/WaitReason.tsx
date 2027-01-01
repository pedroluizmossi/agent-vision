import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { HourglassIcon, PlayIcon, ShieldQuestionIcon } from "lucide-react";
import { type Task } from "@/api";
import { questionsForUser } from "@/lib/asked-question";
import type { ProviderRetry, WaitReason as WaitReasonKind } from "@/bindings/core";
import { dateTime, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";
import { ActionButton } from "./ActionButton";

type WaitingTask = Pick<Task, "status" | "waiting" | "after" | "start_at" | "retry">;

/** Um texto por motivo: motivo novo no daemon é mais uma linha aqui (o tipo cobra). */
const WAIT_TEXT: Record<WaitReasonKind, (task: WaitingTask, t: TFunction) => string | null> = {
  schedule: (task, t) => (task.start_at ? t("wait.schedule", { when: dateTime(task.start_at) }) : null),
  // Sem `after`, a espera é a das dependências do item planejado que ela executa.
  dependency: (task, t) => (task.after ? t("wait.dependency", { id: shortId(task.after) }) : t("wait.workDependencies")),
  slot: (_, t) => t("wait.slot"),
  paused: (_, t) => t("wait.paused"),
  subtask: (_, t) => t("wait.subtask"),
  background: (_, t) => t("wait.background"),
  permission: (_, t) => t("wait.permission"),
};

/** Esperas de uma tarefa rodando: o segundo plano (a CLI trabalha) e a aprovação de uma ferramenta (o usuário). */
const RUNNING_WAITS: ReadonlySet<WaitReasonKind> = new Set(["background", "permission"]);

/** O provedor do modelo falhou e a CLI tenta de novo, com a tentativa quando ela a informa. */
export const retryText = (retry: ProviderRetry, t: TFunction): string =>
  retry.attempt == null ? t("wait.retry")
  : retry.max == null ? t("wait.retryAttempt", { attempt: retry.attempt })
  : t("wait.retryOf", { attempt: retry.attempt, max: retry.max });

/** Por que a tarefa na fila ainda não começou (horário, tarefa anterior, vaga no projeto) ou, rodando, por que ainda
 * não terminou: um comando em segundo plano segue vivo, o agent espera a resposta do usuário, ou o provedor do modelo
 * falhou e a CLI tenta de novo. */
export function waitText(task: WaitingTask, t: TFunction): string | null {
  const waits = task.status === "queued" || (task.status === "running" && task.waiting != null && RUNNING_WAITS.has(task.waiting));
  if (!waits || !task.waiting) return task.status === "running" && task.retry ? retryText(task.retry, t) : null;
  return WAIT_TEXT[task.waiting]?.(task, t) ?? null;
}

/** A tarefa está parada esperando o usuário responder um pedido de permissão (ADR 0028). */
export const waitsForYou = (task: Pick<Task, "status" | "waiting">) => task.status === "running" && task.waiting === "permission";

/** O agent parou à espera do usuário: uma permissão no meio do turno ou uma pergunta. */
export const needsUser = (task: Task) => waitsForYou(task) || questionsForUser(task).length > 0;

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
export function StartNowButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  return (
    <ActionButton id="task.startNow" target={{ kind: "task", task }} className="h-7 px-2 text-xs" hint={t("wait.startNowHint")}>
      <PlayIcon aria-hidden /> {t("wait.startNow")}
    </ActionButton>
  );
}
