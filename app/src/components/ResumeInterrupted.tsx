import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { RotateCwIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { defineControl } from "@/lib/control-actions";

const buttonAction = defineControl("resumeInterrupted.button", "resume.button");


/** Para uma tarefa que o reinício do daemon interrompeu: continua a mesma sessão de onde parou. */
export function ResumeInterrupted({ task }: { task: Task }) {
  const { t } = useTranslation();
  if (!task.interrupted || !task.session_id) return null;
  const resume = () =>
    api.sendMessage(task.id, t("resume.message")).then(
      () => toast.success(t("resume.done")),
      (e: Error) => toast.error(t("resume.error"), { description: e.message }),
    );
  return (
    <div role="status" className="border-line bg-muted flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2 text-sm">
      <span className="min-w-0 flex-1">{t("resume.notice")}</span>
      <Button {...buttonAction.button(() => void resume())} className="bg-primary text-primary-fg border-primary">
        <RotateCwIcon aria-hidden /> {t("resume.button")}
      </Button>
    </div>
  );
}
