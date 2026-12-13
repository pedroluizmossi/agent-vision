import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { followUpPrompt } from "@/lib/follow-up";

/**
 * "Continuar em tarefa nova": abre o Delegar com uma tarefa nova que continua esta (pedido, resultado e arquivos
 * como contexto). O cabeçalho da tarefa oferece no menu "Mais".
 */
export function useFollowUp(task: Task) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const open = async () => {
    setBusy(true);
    // Sem worktree aberta não há diff para listar; a revisão falhar não impede continuar.
    const files = task.worktree?.state === "active" ? await api.taskReview(task.id).then((r) => r.files, () => []) : [];
    setBusy(false);
    runAction("tasks.delegate", { kind: "prefill", prompt: followUpPrompt(task, files, t), cwd: task.cwd });
  };
  return { busy, open: () => void open() };
}
