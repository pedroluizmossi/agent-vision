import { MenuItem } from "@ui-sdk/react/menu";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { SheetIcon } from "lucide-react";
import { api, type TaskFilter } from "@/api";
import { defineControl } from "@/lib/control-actions";

const buttonAction = defineControl("exportTasksButton.button", "exportTasks.button");


/** Baixa as tarefas do filtro em CSV; em português usa `;` (o Excel daqui espera vírgula decimal). */
export function ExportTasksButton({ menu, filter, name }: { menu?: boolean; filter: TaskFilter; name: string }) {
  const { t, i18n } = useTranslation();
  const download = async () => {
    try {
      const sep = i18n.resolvedLanguage?.startsWith("pt") ? ";" : ",";
      const csv = await api.exportTasksCsv(filter, sep);
      const url = URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = `${name}-tarefas.csv`;
      link.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      toast.error(t("exportTasks.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
  const buttonActionProps = buttonAction.bind(() => void download());
  if (menu) return <MenuItem {...buttonActionProps.item}>{t("exportTasks.button")}</MenuItem>;
  return (
    <Button {...buttonActionProps.button}>
      <SheetIcon aria-hidden /> {t("exportTasks.button")}
    </Button>
  );
}
