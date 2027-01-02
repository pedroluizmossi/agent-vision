import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import type { AgentKind, Catalog } from "@/api";
import { CopyButton } from "@/components/CopyButton";
import { useContact } from "@/components/delegate/RemoteSection";
import { ChoiceRow, type Choice } from "@/components/workflows/fields";
import { useMachineCatalog, useMachines, useProjects } from "@/lib/daemon";
import { dateTimeShort } from "@/lib/format";
import { fieldText, type StepDoc, type WorkflowDoc } from "@/lib/workflow-doc";
import { findNamed, inputOf, missingGrant, shareCommand, stepProjects, stepWrites } from "@/lib/workflow-machine";

type Set = (fields: Record<string, unknown>) => void;

const HERE = "here";
const SAME = "same";
const STANDARD = "standard";

/** A máquina que o passo diz e o catálogo dela. Sem máquina, ou com uma que só se sabe ao rodar, não há catálogo: valem as listas daqui. */
export function useStepMachine(step: StepDoc) {
  const query = useMachines();
  const machines = query.data?.machines ?? [];
  const value = fieldText(step.fields, "machine") ?? "";
  const machine = value && !inputOf(value) ? findNamed(machines, value) : undefined;
  const catalog = useMachineCatalog(machine?.id ?? null);
  return { machines, loaded: query.isSuccess, value, machine, catalog, offer: machine ? catalog.data?.catalog : undefined };
}

type StepMachine = ReturnType<typeof useStepMachine>;

/** Onde o passo roda. Vem primeiro porque é a máquina que define as outras listas. Só aparece para quem tem uma, ou num passo que já a usa. */
export function MachineFields({ doc, step, at, set }: { doc: WorkflowDoc; step: StepDoc; at: StepMachine; set: Set }) {
  const { t } = useTranslation();
  const contact = useContact();
  const { machines, loaded, value, machine, offer } = at;
  if (!machines.length && step.fields.machine === undefined && step.fields.machine_project === undefined) return null;
  const inputs: Choice[] = doc.inputs.filter((input) => input.id).map((input) => ({ value: `{{ inputs.${input.id} }}`, label: t("workflows.machine.input", { name: input.prompt || input.id }) }));
  const input = inputOf(value);
  const cited = (id: string) => `{{ inputs.${id} }}`;
  // Duas máquinas com o mesmo nome só se distinguem pelo id.
  const nameOf = (one: { id: string; name: string }) => (machines.filter((other) => other.name === one.name).length > 1 ? one.id : one.name);
  const choices: Choice[] = [{ value: HERE, label: t("machines.here") }, ...machines.map((one) => ({ value: `at:${nameOf(one)}`, label: one.name })), ...inputs];
  const chosen = !value ? HERE : machine ? `at:${nameOf(machine)}` : input ? cited(input) : `at:${value}`;
  const gone = loaded && !!value && !machine && !input;
  if (gone) choices.push({ value: chosen, label: value });
  const project = fieldText(step.fields, "machine_project") ?? "";
  const found = offer && findNamed(offer.projects, project);
  const projectInput = inputOf(project);
  const projects: Choice[] = [
    { value: SAME, label: t("workflows.machine.sameProject") },
    ...[...new Set(offer?.projects.map((one) => one.name))].map((name) => ({ value: `at:${name}`, label: name })),
    ...inputs,
  ];
  const chosenProject = !project ? SAME : projectInput ? cited(projectInput) : `at:${found?.name ?? project}`;
  if (!projects.some((choice) => choice.value === chosenProject)) projects.push({ value: chosenProject, label: project });
  const written = (next: string) => (next.startsWith("at:") ? next.slice(3) : next);
  return (
    <>
      <ChoiceRow label={t("machines.machine")} value={chosen} choices={choices}
        hint={machine
          ? <>{contact(machine)}{!machine.connected && <>. {t("workflows.machine.willWait")}</>}</>
          : <span className={gone ? "text-cancelled" : undefined}>{t(gone ? "workflows.machine.gone" : input ? "workflows.machine.inputHint" : "workflows.machine.hereHint")}</span>}
        // O projeto é da máquina de antes. Quem faz e o modelo ficam: se a nova não os tem, a lista diz.
        onChange={(next) => next !== chosen && set({ machine: next === HERE ? undefined : written(next), machine_project: undefined })} />
      {(value || project) && (
        <ChoiceRow label={t("workflows.machine.project")} value={chosenProject} choices={projects}
          hint={project ? undefined : t("workflows.machine.sameProjectHint")}
          onChange={(next) => next !== chosenProject && set({ machine_project: next === SAME ? undefined : written(next) })} />
      )}
      {value && <p className="text-muted-fg text-xs">{t("workflows.machine.notSent")}</p>}
      {machine && <Missing at={at} machine={machine.name} project={project} writes={stepWrites(step.fields)} />}
    </>
  );
}

/** O que a máquina ainda não liberou para este passo, com o comando a rodar lá. */
function Missing({ at: { catalog }, machine, project, writes }: { at: StepMachine; machine: string; project: string; writes: boolean }) {
  const { t } = useTranslation();
  const here = useProjects();
  if (catalog.isPending) return <p role="status" className="av-shimmer text-muted-fg text-xs">{t("remote.catalog.loading", { machine })}</p>;
  if (catalog.isError) return <p role="alert" className="text-failed text-xs">{catalog.error.message}</p>;
  if (!catalog.data) return <p role="status" className="text-cancelled text-xs">{t("remote.catalog.never", { machine })}</p>;
  const offer = catalog.data.catalog;
  // A liberação de um projeto que só se sabe ao rodar é conferida ali, antes de a execução começar.
  if (inputOf(project) || !here.isSuccess) return null;
  const projects = stepProjects(offer, project, here.data);
  const missing = projects.flatMap((one) => {
    const lacks = missingGrant(one, writes);
    return lacks ? [{ one, lacks }] : [];
  });
  if (projects.length && !missing.length) return null;
  return (
    <div role="status" className="border-cancelled/60 flex flex-col gap-3 rounded-lg border p-3 text-sm">
      {!projects.length && (
        <p>{project ? t("workflows.machine.noProject", { machine, project }) : t(offer.projects.length ? "workflows.machine.noSameName" : "remote.catalog.empty", { machine })}</p>
      )}
      {missing.map(({ one, lacks }) => {
        const names = [...lacks.permissions.map((permission) => t(`machines.permission.${permission}`)), ...(lacks.full ? [t("machines.full.label")] : [])];
        const command = shareCommand(one, offer.projects, writes);
        return (
          <div key={one.id} className="flex flex-col gap-1.5">
            {lacks.git && <p>{t("workflows.machine.noGit", { machine, project: one.name })}</p>}
            {names.length > 0 && (
              <>
                <p>{t("workflows.machine.missing", { machine, project: one.name, what: names.join(", ") })}</p>
                <Field>
                  <FieldLabel className="text-muted-fg text-xs font-normal">{t("workflows.machine.runThere", { machine })}</FieldLabel>
                  <div className="flex items-start gap-1">
                    <Textarea readOnly rows={2} value={command} className="min-h-0 min-w-0 flex-1 font-mono text-xs wrap-anywhere" />
                    <CopyButton text={command} label={t("workflows.machine.copy", { project: one.name })} />
                  </div>
                  {lacks.full && <FieldDescription>{t("workflows.machine.fullHint")}</FieldDescription>}
                </Field>
              </>
            )}
          </div>
        );
      })}
      {!catalog.data.online && <p className="text-muted-fg text-xs">{t("workflows.machine.old", { machine, since: dateTimeShort(catalog.data.fetched_at) })}</p>}
    </div>
  );
}

/** Modelo e esforço pelo catálogo da máquina. Um valor que ela não tem aparece como está. */
export function MachineModelFields({ offer, agent, model, effort, set }: { offer: Catalog; agent: AgentKind; model: string; effort: string; set: Set }) {
  const { t } = useTranslation();
  const models = offer.agents.find((one) => one.kind === agent)?.models ?? [];
  const efforts = models.find((one) => one.id === model)?.efforts ?? [];
  const standard = { value: STANDARD, label: t("remote.machineDefault") };
  const chosen = (value: string) => (value === STANDARD ? undefined : value);
  return (
    <div className="grid grid-cols-2 items-start gap-3">
      <ChoiceRow label={t("delegate.model")} value={model || STANDARD} choices={[standard, ...models.map((one) => ({ value: one.id, label: one.label }))]}
        onChange={(value) => set({ model: chosen(value), effort: undefined })} />
      {(efforts.length > 0 || effort) && (
        <ChoiceRow label={t("delegate.effort")} value={effort || STANDARD}
          choices={[standard, ...efforts.map((id) => ({ value: id, label: t(`delegate.effort.${id}`, { defaultValue: id }) }))]}
          onChange={(value) => set({ effort: chosen(value) })} />
      )}
    </div>
  );
}
