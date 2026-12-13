import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { SheetIcon } from "lucide-react";
import { api, type TaskFilter } from "@/api";

/** Baixa as tarefas do filtro em CSV; em português usa `;` (o Excel daqui espera vírgula decimal). */
export async function downloadTasksCsv(filter: TaskFilter, name: string, t: TFunction, language?: string) {
  try {
    const sep = language?.startsWith("pt") ? ";" : ",";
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
}

/** As tarefas de um filtro qualquer (a tabela); a de um projeto é a ação `project.exportTasks`. */
export function ExportTasksButton({ filter, name }: { filter: TaskFilter; name: string }) {
  const { t, i18n } = useTranslation();
  return (
    <Button onClick={() => void downloadTasksCsv(filter, name, t, i18n.resolvedLanguage)}>
      <SheetIcon aria-hidden /> {t("exportTasks.button")}
    </Button>
  );
}
