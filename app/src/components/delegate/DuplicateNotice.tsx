import { useTranslation } from "react-i18next";
import { CopyIcon } from "lucide-react";
import { succeeded, type Task } from "@/api";
import { relative, shortId } from "@/lib/format";

/** Aviso de pedido repetido, com o link para a tarefa parecida. */
export function DuplicateNotice({ duplicate, onOpen }: { duplicate: Task; onOpen: () => void }) {
  const { t } = useTranslation();
  return (
    <p role="status" className="text-muted-fg flex items-center gap-1.5 text-xs">
      <CopyIcon aria-hidden className="text-queued size-3.5 shrink-0" />
      <span>
        {succeeded(duplicate.status)
          ? t("delegate.duplicate.completed", { when: relative(duplicate.finished_at ?? duplicate.created_at, Date.now()) })
          : t(`delegate.duplicate.${duplicate.status}`)}
      </span>
      <a href={`#/tasks/${duplicate.id}`} onClick={onOpen} className="text-primary underline-offset-2 hover:underline">
        {t("delegate.duplicate.open", { id: shortId(duplicate.id) })}
      </a>
    </p>
  );
}
