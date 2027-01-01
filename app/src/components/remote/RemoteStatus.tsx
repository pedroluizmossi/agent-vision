import { useTranslation } from "react-i18next";
import { CircleHelpIcon, HourglassIcon, UnplugIcon } from "lucide-react";
import type { RemoteTask } from "@/api";
import { StatusBadge } from "@/components/StatusBadge";
import { Ago } from "@/components/LiveTime";
import { cx } from "@/lib/cx";
import { dateTime, dateTimeShort } from "@/lib/format";
import { lastKnown, remoteState, taskOf } from "@/lib/remote-tasks";

/** Em que pé está uma tarefa de outra máquina: o estado dela ou, sem como saber, o da entrega e o do contato. */
export function RemoteStatus({ remote, className }: { remote: RemoteTask; className?: string }) {
  const { t } = useTranslation();
  const state = remoteState(remote);
  const look = cx("inline-flex min-w-0 items-center gap-1.5 text-xs font-medium", className);
  switch (state) {
    case "task":
    case "cancelled":
      return <StatusBadge status={taskOf(remote).status} className={className} />;
    case "rejected":
      return <StatusBadge status="failed" label={t("remote.state.rejected")} className={className} />;
    case "unsure":
      return <span className={cx(look, "text-blocked")}><CircleHelpIcon aria-hidden className="size-3.5 shrink-0" /> {t("remote.state.unsure")}</span>;
    case "waiting":
    case "sent":
      return <span className={cx(look, "text-queued")}><HourglassIcon aria-hidden className="size-3.5 shrink-0" /> {t(`remote.state.${state}`)}</span>;
    case "lost":
    case "detached":
      return (
        <span className={cx(look, "text-muted-fg")} title={dateTime(lastKnown(remote))}>
          <UnplugIcon aria-hidden className="size-3.5 shrink-0" />
          <span className="min-w-0 truncate">{t(`remote.state.${state}`, { since: dateTimeShort(lastKnown(remote)) })}</span>
        </span>
      );
  }
}

/** Quando a máquina confirmou por último o que está na tela. */
export function LastConfirmed({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  if (!remote.confirmed_at) return null;
  return <span title={dateTime(remote.confirmed_at)}>{t("remote.confirmed")} <Ago iso={remote.confirmed_at} /></span>;
}
