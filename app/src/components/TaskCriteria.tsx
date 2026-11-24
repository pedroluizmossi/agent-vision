import { useTranslation } from "react-i18next";
import { ListChecksIcon } from "lucide-react";
import type { Task } from "@/api";

/** Critérios de aceite da tarefa, como foram enviados ao agent. */
export function TaskCriteria({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.criteria?.length) return null;
  return (
    <section aria-labelledby="task-criteria" className="flex flex-col gap-1">
      <h2 id="task-criteria" className="flex items-center gap-1.5 text-sm font-medium">
        <ListChecksIcon aria-hidden className="text-muted-fg size-4" /> {t("task.criteria")}
      </h2>
      <ul className="text-muted-fg list-disc ps-5 text-sm">
        {task.criteria.map((c) => <li key={c}>{c}</li>)}
      </ul>
    </section>
  );
}
