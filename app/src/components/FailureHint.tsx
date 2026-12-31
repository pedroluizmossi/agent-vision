import { useTranslation } from "react-i18next";
import { AlertTriangleIcon } from "lucide-react";
import type { Task } from "@/api";
import { remediesOf } from "@/lib/remedies";
import { CopyButton } from "./CopyButton";
import { FailureActions, useTaskLogin } from "./FailureActions";

/** Numa tarefa que falhou por um motivo reconhecido (limite, login, rede, contexto), diz o que fazer. */
export function FailureHint({ task }: { task: Task }) {
  const { t } = useTranslation();
  const login = useTaskLogin(task);
  if (task.status !== "failed" || !task.failure) return null;
  return (
    <div role="status" aria-label={t("failure.label")} className="border-failed/40 bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <AlertTriangleIcon aria-hidden className="text-failed size-4 shrink-0" />
      <span className="min-w-0 flex-1 basis-64">
        <strong>{t(`failure.${task.failure}.title`)}</strong> {t(`failure.${task.failure}.hint`)}
        {remediesOf(task).includes("login") && (
          <span className="mt-1 flex min-w-0 items-center gap-1">
            <code className="bg-surface min-w-0 truncate rounded-sm px-1.5 py-0.5 font-mono text-xs" title={login}>{login}</code>
            <CopyButton text={login} label={t("failure.copyLogin")} />
          </span>
        )}
      </span>
      <span className="flex flex-wrap gap-2"><FailureActions task={task} /></span>
    </div>
  );
}
