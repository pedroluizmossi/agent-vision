import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useCreateRemoteTask, useMachineCatalog, useMachines } from "@/lib/daemon";
import { remoteSpec, type RemoteFields } from "@/lib/remote-delegate";
import type { UserSettings } from "@/lib/user-settings";

/** Nova tarefa em outra máquina. `machine` nulo: é neste computador, e vale o formulário de sempre. */
export function useRemoteDelegate(open: boolean, defaults: UserSettings) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const machines = useMachines().data?.machines ?? [];
  // A última usada num envio, com o projeto dela. Como `av.lastProject`, só muda ao enviar.
  const [last, setLast] = usePersistentState<{ machine: string; project: string } | null>("av.lastMachine", null);
  const fresh = (projectId: string | null): RemoteFields => ({
    projectId, agent: null, presetId: null, account: null, model: null, effort: null, autonomy: defaults.autonomy, isolated: defaults.delegateIsolated,
  });
  const [machineId, setMachineId] = useState<string | null>(null);
  const [fields, setFields] = useState(() => fresh(null));
  const machine = machines.find((m) => m.id === machineId) ?? null;
  const catalog = useMachineCatalog(machine?.id ?? null, open);
  const create = useCreateRemoteTask();
  const choose = (id: string | null) => {
    create.reset();
    setMachineId(id);
    setFields(fresh(last?.machine === id ? last.project : null));
  };
  const offer = catalog.data?.catalog;
  return {
    machines, machine, catalog, fields, choose,
    /** Ao abrir: a última máquina, ou este computador quando o pedido já vem com um projeto daqui. */
    start: (here: boolean) => choose(here ? null : last?.machine ?? null),
    change: (patch: Partial<RemoteFields>) => setFields((current) => ({ ...current, ...patch })),
    /** O último envio foi daqui mesmo. */
    usedHere: () => setLast(null),
    canSubmit: (prompt: string) => !!machine && !!offer && !create.isPending && remoteSpec(fields, offer, prompt) !== null,
    submitting: create.isPending,
    error: create.error ? create.error.message : null,
    submit: async (prompt: string): Promise<boolean> => {
      const spec = machine && offer && !create.isPending ? remoteSpec(fields, offer, prompt) : null;
      if (!machine || !spec) return false;
      try {
        const remote = await create.mutateAsync({ machine_id: machine.id, spec });
        setLast({ machine: machine.id, project: spec.project_id });
        toast.success(t(remote.online ? "remote.submitted" : "remote.submittedWaiting", { machine: machine.name }));
        void navigate({ to: "/machines/$machineId/tasks/$remoteId", params: { machineId: remote.machine_id, remoteId: remote.id }, search: (s) => s });
        return true;
      } catch {
        // O erro aparece no formulário, pelo `error`, e o texto fica.
        return false;
      }
    },
  };
}

export type RemoteDelegate = ReturnType<typeof useRemoteDelegate>;
