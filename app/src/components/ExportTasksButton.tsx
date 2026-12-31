import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { SheetIcon } from "lucide-react";
import { api, type TaskFilter } from "@/api";
import { saveCsv } from "@/lib/usage-csv";

/** Baixa as tarefas do filtro em CSV; em português usa `;` (o Excel daqui espera vírgula decimal). */
export async function downloadTasksCsv(filter: TaskFilter, name: string, t: TFunction, language?: string) {
  try {
    const sep = language?.startsWith("pt") ? ";" : ",";
    const csv = await api.exportTasksCsv(filter, sep);
    saveCsv(csv, `${name}-${t("exportTasks.file")}.csv`);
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
