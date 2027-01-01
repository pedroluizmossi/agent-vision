import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { AlertTriangleIcon, TimerResetIcon, XIcon } from "lucide-react";
import type { Task } from "@/api";
import { useAskLimitResume, useCancelLimitResume } from "@/lib/daemon";
import { dayMonth, shortTime } from "@/lib/format";
import { onlyBackground } from "@/lib/handoff";
import { remediesOf } from "@/lib/remedies";
import { CopyButton } from "./CopyButton";
import { FailureActions, useTaskLogin } from "./FailureActions";

const isToday = (at: string) => new Date(at).toDateString() === new Date().toDateString();

/** Numa tarefa que falhou, ou cuja resposta falhou com algo ainda em segundo plano, por um motivo reconhecido (limite, login, rede, contexto), diz o que fazer. */
export function FailureHint({ task }: { task: Task }) {
  const { t } = useTranslation();
  const login = useTaskLogin(task);
  const cancel = useCancelLimitResume();
  const ask = useAskLimitResume();
  const held = onlyBackground(task);
  if ((task.status !== "failed" && !held) || !task.failure) return null;
  // A conversa parada no limite que vai continuar sozinha diz quando, no lugar do conserto.
  const back = task.limit_resume;
  // Subtarefa, pedido de um terminal e passo de workflow são de quem os abriu.
  const canAsk = !back && task.failure === "rate_limit" && !!task.session_id && !task.parent_id && !task.terminal && !task.meta?.["workflow-run.id"];
  const error = (back ? cancel : ask).error;
  return (
    <div role="status" aria-label={t("failure.label")} className="border-failed/40 bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <AlertTriangleIcon aria-hidden className="text-failed size-4 shrink-0" />
      <span className="min-w-0 flex-1 basis-64">
        <strong>{t(`failure.${task.failure}.title`)}</strong>{" "}
        {back
          ? t(isToday(back.at) ? "limitResume.at" : "limitResume.on", { date: dayMonth(back.at), time: shortTime(back.at) })
          : t(`failure.${task.failure}.hint`)}
        {held && <span className="text-muted-fg block text-xs">{t("failure.background")}</span>}
        {error && <span role="alert" className="text-failed block text-xs">{error.message}</span>}
        {remediesOf(task).includes("login") && (
          <span className="mt-1 flex min-w-0 items-center gap-1">
            <code className="bg-surface min-w-0 truncate rounded-sm px-1.5 py-0.5 font-mono text-xs" title={login}>{login}</code>
            <CopyButton text={login} label={t("failure.copyLogin")} />
          </span>
        )}
      </span>
      <span className="flex flex-wrap gap-2">
        {back && (
          <Button disabled={cancel.isPending} title={t("limitResume.cancelHint")} onClick={() => cancel.mutate(task.id)}>
            <XIcon aria-hidden /> {t("limitResume.cancel")}
          </Button>
        )}
        {canAsk && (
          <Button disabled={ask.isPending} title={t("limitResume.askHint")} onClick={() => ask.mutate(task.id)}>
            <TimerResetIcon aria-hidden /> {t("limitResume.ask")}
          </Button>
        )}
        <FailureActions task={task} />
      </span>
    </div>
  );
}
