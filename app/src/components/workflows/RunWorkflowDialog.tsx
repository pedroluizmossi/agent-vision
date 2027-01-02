import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { PlayIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { api, type WorkflowInfo, type WorkflowRun } from "@/api";
import { PartChip } from "@/components/ContextChips";
import { AttachButton, AttachmentStrip, useAttachmentDraft } from "@/components/ComposerParts";
import { WorkflowInputFields } from "@/components/workflows/WorkflowInputFields";
import { PRIMARY } from "@/components/bots/BotsArea";
import { attachmentLabel } from "@/lib/attachments";
import { useProjects } from "@/lib/daemon";
import { useRunWorkflow } from "@/lib/daemon/workflows";
import { requestInput } from "@/lib/recipes";
import { initialInputs, inputsOf, missingInputs, workflowTitle } from "@/lib/workflows";

/**
 * Roda um workflow: em que projeto, com que entradas e arquivos. `project`: o da última execução, já escolhido. `again`: abre com
 * tudo o que essa execução usou.
 */
export function RunWorkflowDialog({ workflow, project: suggested, again, onStarted, onClose }: {
  workflow: WorkflowInfo;
  project?: string;
  again?: WorkflowRun;
  onStarted: (run: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const run = useRunWorkflow();
  const [chosen, setChosen] = useState<string | null>(null);
  const [values, setValues] = useState(() => (again ? inputsOf(workflow.inputs, again.inputs) : initialInputs(workflow.inputs)));
  const [parts, setParts] = useState(again?.parts ?? []);
  const files = useAttachmentDraft((file) => api.uploadPendingAttachment(file));
  const lost = useFilesOf(again, files.addFiles);
  const known = (id: string | null | undefined) => projects.find((p) => p.id === id)?.id;
  const project = known(chosen) ?? known(again?.project ?? suggested) ?? (projects.length === 1 ? projects[0]!.id : null);
  // Só as referências já são um pedido.
  const missing = missingInputs(workflow.inputs, values).filter((input) => parts.length === 0 || input.id !== requestInput(workflow));
  const ready = !!project && missing.length === 0 && !run.isPending && !files.uploading;
  const items = projects.map((p) => ({ value: p.id, label: p.name }));
  const submit = () => {
    if (!ready) return;
    run.mutate({ name: workflow.name, project, inputs: values, attachments: files.ready.map((a) => a.name), parts }, {
      onSuccess: (started) => {
        onClose();
        onStarted(started.id);
      },
    });
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("workflows.runTitle", { name: workflowTitle(workflow) })}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t(`workflows.runText.${workflow.permission}`)}</DialogDescription>
        </div>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => { e.preventDefault(); submit(); }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              submit();
            }
          }}
        >
          <Field>
            <FieldLabel>{t("workflows.project")}</FieldLabel>
            <Select value={project} items={items} placeholder={t("workflows.chooseProject")} onValueChange={(v) => typeof v === "string" && setChosen(v)}>
              <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
              <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
            </Select>
          </Field>
          <WorkflowInputFields inputs={workflow.inputs} values={values} onChange={setValues} />
          {parts.length > 0 && (
            <div role="group" aria-label={t("part.sent")} className="flex flex-wrap gap-1.5">
              {parts.map((part, i) => (
                <PartChip key={i} part={part} projectId={project ?? undefined} busy={run.isPending}
                  replace={(next) => setParts((all) => all.map((other) => (other === part ? next : other)))}
                  remove={() => setParts((all) => all.filter((other) => other !== part))} />
              ))}
            </div>
          )}
          <div className="flex flex-col items-start gap-2">
            <AttachmentStrip draft={files} />
            <AttachButton draft={files} className="h-8 gap-1.5 text-xs">{t("workflows.attach")}</AttachButton>
            {(files.error || lost) && <p role="alert" className="text-failed text-xs">{files.error ?? t("workflows.attachLost")}</p>}
          </div>
          {run.isError && <p role="alert" className="text-failed text-sm wrap-anywhere">{run.error.message}</p>}
          <div className="flex items-center justify-end gap-2">
            <DialogClose>{t("workflows.cancel")}</DialogClose>
            <Button type="submit" className={PRIMARY} disabled={!ready}>
              <PlayIcon aria-hidden className="size-4" /> <span>{t("workflows.run")}</span>
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Traz os arquivos de uma execução anterior para o rascunho, uma vez. Devolve se algum não existe mais. */
function useFilesOf(run: WorkflowRun | undefined, add: (files: File[]) => void) {
  const [lost, setLost] = useState(false);
  const started = useRef(false);
  const latest = useRef(add);
  latest.current = add;
  useEffect(() => {
    if (!run || started.current) return;
    started.current = true;
    void Promise.allSettled((run.attachments ?? []).map(async ({ name, mime }) => {
      const blob = await api.attachmentBlob(run.id, name);
      return new File([blob], attachmentLabel(name), { type: mime });
    })).then((loaded) => {
      latest.current(loaded.flatMap((file) => (file.status === "fulfilled" ? [file.value] : [])));
      setLost(loaded.some((file) => file.status === "rejected"));
    });
  }, [run]);
  return lost;
}
