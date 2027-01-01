import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ArrowRightIcon, MonitorIcon } from "lucide-react";
import type { RemoteTask } from "@/api";
import { remoteWaits } from "@/lib/attention";
import { remoteTasksQuery } from "@/lib/daemon/remote";
import { taskOf } from "@/lib/remote-tasks";

const waiting = (remotes: RemoteTask[]) => remotes.filter(remoteWaits);

/** As tarefas das outras máquinas que esperam o usuário. */
export const useRemoteWaiting = () => useQuery({ ...remoteTasksQuery, select: waiting });

/**
 * Quantas tarefas das outras máquinas esperam o usuário, à parte das contagens daqui. Uma só abre a conversa dela; várias, a tabela
 * com os estados delas, que é onde todas aparecem juntas.
 */
export function RemoteWaiting({ remotes, onOpen }: { remotes: readonly RemoteTask[]; onOpen?: () => void }) {
  const { t } = useTranslation();
  const [first, ...others] = remotes;
  if (!first) return null;
  const className = "border-line hover:bg-muted flex items-center gap-2 rounded-lg border p-3 text-sm no-underline";
  const text = <>
    <MonitorIcon aria-hidden className="text-waiting size-4 shrink-0" />
    <span className="min-w-0 flex-1">{t("remote.waitingYou", { count: remotes.length })}</span>
    <ArrowRightIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
  </>;
  return others.length
    ? <Link to="/tasks" search={{ status: [...new Set(remotes.map((remote) => taskOf(remote).status))].join(",") }} onClick={onOpen} className={className}>{text}</Link>
    : <Link to="/machines/$machineId/tasks/$remoteId" params={{ machineId: first.machine_id, remoteId: first.id }} search={(s) => s} onClick={onOpen} className={className}>{text}</Link>;
}
