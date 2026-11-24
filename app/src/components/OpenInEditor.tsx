import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CodeIcon } from "lucide-react";
import { api } from "@/api";

/** Abre a pasta (da tarefa ou do projeto) no editor configurado no daemon. */
export function OpenInEditor({ target }: { target: { task: string } | { project: string } }) {
  const { t } = useTranslation();
  const open = () =>
    ("task" in target ? api.openTaskInEditor(target.task) : api.openProjectInEditor(target.project)).then(
      (r) => toast.success(t("editor.opened"), { description: r.opened }),
      (e: Error) => toast.error(t("editor.error"), { description: e.message }),
    );
  return (
    <Button onClick={() => void open()} title={t("editor.hint")}>
      <CodeIcon aria-hidden /> {t("editor.open")}
    </Button>
  );
}
