import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import type { Task } from "@/api";
import { shortId } from "@/lib/format";

/** Aviso de que outra tarefa já escreve na pasta, com o link para ela. */
export function FolderNotice({ task, onOpen }: { task: Task; onOpen: () => void }) {
  const { t } = useTranslation();
  return (
    <p role="status" className="text-muted-fg flex items-center gap-1.5 text-xs">
      <TriangleAlertIcon aria-hidden className="text-cancelled size-3.5 shrink-0" />
      <span>{t("delegate.folderBusy")}</span>
      <a href={`#/tasks/${task.id}`} onClick={onOpen} className="text-primary shrink-0 underline-offset-2 hover:underline">
        {t("delegate.duplicate.open", { id: shortId(task.id) })}
      </a>
    </p>
  );
}
