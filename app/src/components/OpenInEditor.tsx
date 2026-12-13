import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { api } from "@/api";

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
