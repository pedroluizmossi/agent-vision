import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { AlertTriangleIcon, ArrowRightLeftIcon, CopyIcon, MessageSquarePlusIcon, RotateCwIcon, XIcon } from "lucide-react";
import type { AgentKind, Task } from "@/api";
import { runAction } from "@/lib/actions";
import { useCancelLimitResume } from "@/lib/daemon";
import { dateTimeShort, timeOfDay } from "@/lib/format";
import { openHandoff } from "@/lib/handoff";
import { ActionButton } from "./ActionButton";

const LOGIN: Record<AgentKind, string> = { claude_code: "claude /login", codex: "codex login", omp: "omp", agy: "agy login" };

/** Só a hora, se for hoje. */
const resumeTime = (at: string) => (new Date(at).toDateString() === new Date().toDateString() ? timeOfDay(at) : dateTimeShort(at));

/** Numa tarefa que falhou por um motivo reconhecido (limite, login, rede, contexto), diz o que fazer. */
export function FailureHint({ task }: { task: Task }) {
  const { t } = useTranslation();
  const cancel = useCancelLimitResume();
  if (task.status !== "failed" || !task.failure) return null;
  const kind = task.failure;
  const back = task.limit_resume;
  // Num timeout, reenviar repetiria o mesmo limite: o botão abre o Delegar para ajustar.
  const fresh = () => runAction("tasks.delegate", {
    kind: "prefill",
    prompt: t("failure.freshPrompt", { prompt: task.prompt, summary: task.summary ?? "" }),
    cwd: task.cwd,
  });
  return (
    <div role="status" aria-label={t("failure.label")} className="border-failed/40 bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <AlertTriangleIcon aria-hidden className="text-failed size-4 shrink-0" />
      <span className="min-w-0 flex-1">
        <strong>{t(`failure.${kind}.title`)}</strong>{" "}
        {back ? t("limitResume.at", { time: resumeTime(back.at) }) : t(`failure.${kind}.hint`)}
        {cancel.isError && <span role="alert" className="text-failed block text-xs">{cancel.error.message}</span>}
      </span>
      {back && (
        <Button disabled={cancel.isPending} title={t("limitResume.cancelHint")} onClick={() => cancel.mutate(task.id)}>
          <XIcon aria-hidden /> {t("limitResume.cancel")}
        </Button>
      )}
      {kind === "auth" && (
        <span className="flex items-center gap-1">
          <code className="font-mono text-xs">{LOGIN[task.agent]}</code>
          <Button
            aria-label={t("failure.copyLogin")}
            className="h-7 px-2"
            onClick={() => void navigator.clipboard.writeText(LOGIN[task.agent]).then(() => toast.success(t("failure.copied")))}
          >
            <CopyIcon aria-hidden className="size-3.5" />
          </Button>
        </span>
      )}
      {/* Cota ou login de uma CLI: a conversa pode seguir noutra, com o histórico (ADR 0049). */}
      {(kind === "rate_limit" || kind === "auth") && task.session_id && !task.worktree && (
        <Button onClick={() => openHandoff({ agent: task.agent, sessionId: task.session_id!, cwd: task.cwd })}>
          <ArrowRightLeftIcon aria-hidden /> {t("session.handoff")}
        </Button>
      )}
      {kind === "timeout" ? (
        <Button onClick={() => runAction("tasks.delegate", task)}>
          <RotateCwIcon aria-hidden /> {t("task.editRetry")}
        </Button>
      ) : kind === "context" ? (
        <Button onClick={fresh}>
          <MessageSquarePlusIcon aria-hidden /> {t("failure.fresh")}
        </Button>
      ) : (
        <ActionButton id="task.retry" target={{ kind: "task", task }}>
          <RotateCwIcon aria-hidden /> {t("failure.retry")}
        </ActionButton>
      )}
    </div>
  );
}
