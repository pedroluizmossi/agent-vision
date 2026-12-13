import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CodeIcon } from "lucide-react";
import { api } from "@/api";
import { defineControl } from "@/lib/control-actions";

const hintAction = defineControl("openInEditor.hint", "editor.hint");


/** Abre a pasta (da tarefa ou do projeto) no editor configurado no daemon. */
type EditorTarget = { task: string } | { project: string };

export function useOpenInEditor(target: EditorTarget) {
  const { t } = useTranslation();
  return () =>
    ("task" in target ? api.openTaskInEditor(target.task) : api.openProjectInEditor(target.project)).then(
      (r) => toast.success(t("editor.opened"), { description: r.opened }),
      (e: Error) => toast.error(t("editor.error"), { description: e.message }),
    );
}

export function OpenInEditor({ target }: { target: EditorTarget }) {
  const { t } = useTranslation();
  const open = useOpenInEditor(target);
  return (
    <Button {...hintAction.button(() => void open())} title={t("editor.hint")}>
      <CodeIcon aria-hidden /> {t("editor.open")}
    </Button>
  );
}
