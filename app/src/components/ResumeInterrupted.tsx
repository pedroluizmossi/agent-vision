import { useTranslation } from "react-i18next";
import { type Task } from "@/api";
import { ActionButton } from "./ActionButton";

/** Para uma tarefa que o reinício do daemon interrompeu: continua a mesma sessão de onde parou. */
export function ResumeInterrupted({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.interrupted || !task.session_id) return null;
  return (
    <div role="status" className="border-line bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <span className="min-w-0 flex-1">{t("resume.notice")}</span>
      <ActionButton id="task.resume" target={{ kind: "task", task }} className="bg-primary text-primary-fg border-primary" />
    </div>
  );
}
