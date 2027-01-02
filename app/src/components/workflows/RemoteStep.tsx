import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ArrowRightIcon, MonitorIcon, UnplugIcon } from "lucide-react";
import type { RemoteTask, StepRemote, WorkflowStepRun } from "@/api";
import { RemoteAsks } from "@/components/remote/RemoteAsks";
import { RemoteStatus } from "@/components/remote/RemoteStatus";
import { cx } from "@/lib/cx";
import { useMachines, useRemoteTasks } from "@/lib/daemon";
import { dateTimeShort } from "@/lib/format";
import { mayStillRun, remoteState } from "@/lib/remote-tasks";
import { validateRootSearch } from "@/router-search";

const LINK = "text-primary text-xs underline-offset-2 hover:underline";

/** A conversa da tarefa na máquina. A tarefa daqui, quando há, só guarda o trabalho. */
export function RemoteStepLink({ remote, label, children }: { remote: Pick<StepRemote, "machine" | "task">; label: string; children: string }) {
  if (!remote.task) return null;
  return (
    <Link to="/machines/$machineId/tasks/$remoteId" params={{ machineId: remote.machine, remoteId: remote.task }} search={(s) => validateRootSearch(s)} aria-label={label} className={LINK}>
      {children}
    </Link>
  );
}

/** A parte de outra máquina num passo: qual é, em que fase, por que espera e o que o agent de lá pergunta. `there`: a tarefa, se ainda está aqui. */
export function RemoteStep({ step, remote, name, there }: { step: WorkflowStepRun; remote: StepRemote; name: string; there?: RemoteTask | null }) {
  const { t } = useTranslation();
  const machines = useMachines().data?.machines;
  const machine = machines?.find((one) => one.id === remote.machine);
  const running = step.status === "running";
  // Depois de o trabalho chegar, a máquina não faz mais falta.
  const needed = running && remote.phase !== "done";
  const removed = !!machines && !machine;
  // Com o pedido feito, o que o segura antes de o agent trabalhar: a máquina, a resposta dela ou a fila de lá.
  const state = there && remoteState(there);
  const held = needed && there && (state === "waiting" || state === "sent" || state === "withheld" || (state === "task" && ["queued", "preparing"].includes(there.task!.status)));
  return (
    <div className="flex flex-col gap-1.5 text-xs">
      <p className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
        <span className="text-fg inline-flex min-w-0 items-center gap-1 font-medium">
          <MonitorIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
          <span className="sr-only">{t("machines.machine")}: </span>
          <span className="truncate">{remote.machine_name}</span>
        </span>
        <span className="min-w-0 truncate">{remote.project_name}</span>
        {(running || remote.phase === "done") && <span>{t(`workflows.remote.${remote.phase}`)}</span>}
        {held && <RemoteStatus remote={there} />}
      </p>
      {needed && removed && <Notice>{t("remote.detachedNote", { machine: remote.machine_name })}</Notice>}
      {needed && machine && !machine.connected && (
        <Notice>{t(machine.last_seen_at ? "workflows.remote.offline" : "workflows.remote.never", { machine: remote.machine_name, since: machine.last_seen_at && dateTimeShort(machine.last_seen_at) })}</Notice>
      )}
      {needed && remote.waiting && <p className="text-muted-fg wrap-anywhere">{t("workflows.remote.waiting", { reason: remote.waiting })}</p>}
      {remote.later && <p className="text-muted-fg wrap-anywhere">{t("workflows.remote.later", { machine: remote.machine_name })}{remote.waiting && <> {t("workflows.remote.waiting", { reason: remote.waiting })}</>}</p>}
      {remote.notice && <p className="text-muted-fg wrap-anywhere">{t("workflows.remote.notice", { notice: remote.notice })}</p>}
      {running && there?.delivery === "unsure" && (
        <p className="text-waiting flex flex-wrap items-center gap-x-2">
          {t("workflows.remote.unsure", { machine: remote.machine_name })}
          <RemoteStepLink remote={remote} label={t("workflows.remote.decideOf", { name })}>{t("workflows.remote.decide")}</RemoteStepLink>
        </p>
      )}
      {running && there && <RemoteAsks remote={there} />}
    </div>
  );
}

function Notice({ children }: { children: string }) {
  return <p role="status" className="text-cancelled flex items-start gap-1.5"><UnplugIcon aria-hidden className="mt-px size-3.5 shrink-0" /> <span className="min-w-0">{children}</span></p>;
}

/** Numa execução que já parou: as tarefas que a máquina ainda não confirmou que pararam. */
export function StillThere({ steps, nameOf }: { steps: readonly WorkflowStepRun[]; nameOf: (step: WorkflowStepRun) => string }) {
  const { t } = useTranslation();
  const remotes = useRemoteTasks().data;
  const left = steps.flatMap((step) => {
    const there = step.remote?.task && remotes?.find((remote) => remote.id === step.remote!.task);
    return there && mayStillRun(there) ? [{ step, there }] : [];
  });
  if (!left.length) return null;
  return (
    <section aria-label={t("workflows.remote.still")} className="border-cancelled/60 flex flex-col gap-2 rounded-lg border p-3 text-sm">
      <h3 className="font-medium">{t("workflows.remote.still")}</h3>
      <p className="text-muted-fg text-xs">{t("workflows.remote.stillText")}</p>
      <ul className="flex flex-col gap-1">
        {left.map(({ step, there }) => (
          <li key={step.step} className="flex flex-col gap-1.5">
            <Link to="/machines/$machineId/tasks/$remoteId" params={{ machineId: there.machine_id, remoteId: there.id }} search={(s) => validateRootSearch(s)}
              className="hover:bg-muted flex min-w-0 flex-wrap items-center gap-x-2 rounded-md px-1 py-0.5 no-underline">
              <span className="min-w-0 truncate">{nameOf(step)}</span>
              <span className="text-muted-fg min-w-0 truncate text-xs">{there.machine_name}</span>
              <RemoteStatus remote={there} />
              <ArrowRightIcon aria-hidden className="text-muted-fg ms-auto size-4 shrink-0" />
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** No lugar da conversa de uma tarefa que só guarda o trabalho feito em outra máquina: o que ela é, e o caminho para a conversa de verdade. */
export function KeptWorkNotice({ remote, className }: { remote: StepRemote; className?: string }) {
  const { t } = useTranslation();
  const machine = remote.machine_name;
  return (
    <section aria-label={t("workflows.kept.label", { machine })} className={cx("border-line flex flex-wrap items-center justify-between gap-3 rounded-lg border p-3 text-sm", className)}>
      <div className="flex min-w-0 flex-1 basis-64 items-start gap-2">
        <MonitorIcon aria-hidden className="text-muted-fg mt-0.5 size-4 shrink-0" />
        <div className="flex min-w-0 flex-col gap-1">
          <p className="font-medium">{t(remote.phase === "done" ? "workflows.kept.done" : "workflows.kept.open", { machine })}</p>
          <p className="text-muted-fg">{t("workflows.kept.text", { machine })}</p>
        </div>
      </div>
      {remote.task && (
        <Link to="/machines/$machineId/tasks/$remoteId" params={{ machineId: remote.machine, remoteId: remote.task }} search={(s) => validateRootSearch(s)}
          className="border-line hover:bg-muted inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 font-medium no-underline">
          {t("workflows.kept.openThere", { machine })} <ArrowRightIcon aria-hidden className="size-4" />
        </Link>
      )}
    </section>
  );
}
