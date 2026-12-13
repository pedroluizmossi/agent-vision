import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { jobOf } from "@/lib/actions/jobs";
import { useCancelJob } from "@/lib/jobs";

/** Quem executa as ações de job (`lib/actions/jobs.ts`), montado uma vez no shell. */
export function JobActionHost() {
  const { t } = useTranslation();
  const cancel = useCancelJob();
  const { busy, track } = useBusyKeys();
  useTargetHandler("job.cancel", jobOf, ({ job }) => track(job.id, () => cancel.mutateAsync(job.id))
    .catch((e: Error) => void toast.error(t("activity.cancelError"), { description: e.message })),
  ({ job }) => !busy.has(job.id));
  return null;
}
