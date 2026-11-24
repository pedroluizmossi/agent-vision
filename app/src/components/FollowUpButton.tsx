import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ForwardIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { runCommand } from "@/lib/commands";
import { followUpPrompt } from "@/lib/follow-up";

/** Abre o Delegar com uma tarefa nova que continua esta (pedido, resultado e arquivos como contexto). */
export function FollowUpButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const open = async () => {
    setBusy(true);
    // Sem worktree aberta não há diff para listar; a revisão falhar não impede continuar.
    const files = task.worktree?.state === "active" ? await api.taskReview(task.id).then((r) => r.files, () => []) : [];
    setBusy(false);
    runCommand("delegate", { kind: "prefill", prompt: followUpPrompt(task, files, t), cwd: task.cwd });
  };
  return (
    <Button disabled={busy} onClick={() => void open()}>
      <ForwardIcon aria-hidden /> {t("followUp.button")}
    </Button>
  );
}
