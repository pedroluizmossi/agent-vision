import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { AlertTriangleIcon, CopyIcon, MessageSquarePlusIcon, RotateCwIcon } from "lucide-react";
import type { AgentKind, Task } from "@/api";
import { runAction } from "@/lib/actions";
import { useRetryTask } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const copyLoginAction = defineControl("failureHint.copyLogin", "failure.copyLogin");
const freshAction = defineControl("failureHint.fresh", "failure.fresh");
const retryAction = defineControl("failureHint.retry", "failure.retry");


const LOGIN: Record<AgentKind, string> = { claude_code: "claude /login", codex: "codex login", omp: "omp", agy: "agy login" };

/** Numa tarefa que falhou por um motivo reconhecido (limite, login, rede, contexto), diz o que fazer. */
export function FailureHint({ task }: { task: Task }) {
  const { t } = useTranslation();
  const retry = useRetryTask();
  if (task.status !== "failed" || !task.failure) return null;
  const kind = task.failure;
  // Num timeout, reenviar repetiria o mesmo limite: o botão abre o Delegar para ajustar.
  const resend = () =>
    retry.mutateAsync(task.id).then(
      () => toast.success(t("failure.retried")),
      (e: Error) => toast.error(t("failure.retryError"), { description: e.message }),
    );
  const fresh = () => runAction("tasks.delegate", {
    kind: "prefill",
    prompt: t("failure.freshPrompt", { prompt: task.prompt, summary: task.summary ?? "" }),
    cwd: task.cwd,
  });
  return (
    <div role="status" aria-label={t("failure.label")} className="border-failed/40 bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <AlertTriangleIcon aria-hidden className="text-failed size-4 shrink-0" />
      <span className="min-w-0 flex-1">
        <strong>{t(`failure.${kind}.title`)}</strong> {t(`failure.${kind}.hint`)}
      </span>
      {kind === "auth" && (
        <span className="flex items-center gap-1">
          <code className="font-mono text-xs">{LOGIN[task.agent]}</code>
          <Button
            aria-label={t("failure.copyLogin")}
            className="h-7 px-2"
            {...copyLoginAction.button(() => void navigator.clipboard.writeText(LOGIN[task.agent]).then(() => toast.success(t("failure.copied"))))}
          >
            <CopyIcon aria-hidden className="size-3.5" />
          </Button>
        </span>
      )}
      {kind === "timeout" ? (
        <Button onClick={() => runAction("tasks.delegate", task)}>
          <RotateCwIcon aria-hidden /> {t("task.editRetry")}
        </Button>
      ) : kind === "context" ? (
        <Button {...freshAction.button(fresh)}>
          <MessageSquarePlusIcon aria-hidden /> {t("failure.fresh")}
        </Button>
      ) : (
        <Button {...retryAction.button(() => void resend(), { disabled: retry.isPending })}>
          <RotateCwIcon aria-hidden /> {t("failure.retry")}
        </Button>
      )}
    </div>
  );
}
