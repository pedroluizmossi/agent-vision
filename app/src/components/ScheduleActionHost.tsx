import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { Schedule } from "@/api";
import { invalidateActions, runAction, useActionHandler, type ActionContext } from "@/lib/actions";
import { scheduleOf } from "@/lib/actions/schedules";
import { useDeleteSchedule, useRunScheduleNow, useSaveSchedule } from "@/lib/daemon";
import { scheduleInputOf } from "@/lib/schedules";

/** Quem executa as ações de agendamento (`lib/actions/schedules.ts`), montado uma vez no shell. */
export function ScheduleActionHost() {
  const save = useSaveSchedule();
  const run = useRunScheduleNow();
  const [deleting, setDeleting] = useState<Schedule>();
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { invalidateActions(); }, [busy]);

  const track = <T,>(key: string, work: () => Promise<T>) => {
    setBusy((prev) => new Set(prev).add(key));
    return work().catch((e: Error) => void toast.error(e.message)).finally(() => setBusy((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    }));
  };
  const free = (op: string) => (ctx: ActionContext) => !busy.has(`${op}:${scheduleOf(ctx)?.id}`);
  // A lista abaixo é fixa: os hooks rodam sempre na mesma ordem.
  const handle = (id: string, work: (schedule: Schedule) => unknown, op?: string) =>
    useActionHandler(id, (ctx) => {
      const schedule = scheduleOf(ctx);
      if (!schedule) return false;
      void work(schedule);
    }, op ? free(op) : undefined);

  handle("schedule.runNow", (s) => track(`run:${s.id}`, () => run.mutateAsync(s.id)), "run");
  handle("schedule.edit", (s) => runAction("schedules.new", { scheduleId: s.id }));
  handle("schedule.toggle", (s) => track(`save:${s.id}`, () =>
    save.mutateAsync({ id: s.id, input: { ...scheduleInputOf(s), enabled: !s.enabled } })), "save");
  handle("schedule.delete", setDeleting);

  return deleting && <DeleteSchedule key={deleting.id} schedule={deleting} close={() => setDeleting(undefined)} />;
}

function DeleteSchedule({ schedule, close }: { schedule: Schedule; close: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteSchedule();
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("schedules.delete.title", { name: schedule.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("schedules.delete.hint")}</AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("botLinks.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={t("schedules.delete.title", { name: schedule.name })}
            onClick={() => void remove.mutateAsync(schedule.id).then(close, () => undefined)}>
            {t("schedules.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
