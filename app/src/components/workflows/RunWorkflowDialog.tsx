import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PlayIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { WorkflowInfo, WorkflowInput } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { useProjects } from "@/lib/daemon";
import { useRunWorkflow } from "@/lib/daemon/workflows";
import { initialInputs, missingInputs, workflowTitle } from "@/lib/workflows";

/** Roda um workflow: em que projeto e com que entradas. `project`: o da última execução, já escolhido. */
export function RunWorkflowDialog({ workflow, project: suggested, onStarted, onClose }: {
  workflow: WorkflowInfo;
  project?: string;
  onStarted: (run: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const run = useRunWorkflow();
  const [chosen, setChosen] = useState<string | null>(null);
  const [values, setValues] = useState(() => initialInputs(workflow.inputs));
  const known = (id: string | null | undefined) => projects.find((p) => p.id === id)?.id;
  const project = known(chosen) ?? known(suggested) ?? (projects.length === 1 ? projects[0]!.id : null);
  const missing = missingInputs(workflow.inputs, values);
  const ready = !!project && missing.length === 0 && !run.isPending;
  const items = projects.map((p) => ({ value: p.id, label: p.name }));
  const submit = () => {
    if (!ready) return;
    run.mutate({ name: workflow.name, project, inputs: values }, {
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
          {workflow.inputs.map((input) => (
            <InputField key={input.id} input={input} value={values[input.id] ?? ""} onChange={(value) => setValues((old) => ({ ...old, [input.id]: value }))} />
          ))}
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

function InputField({ input, value, onChange }: { input: WorkflowInput; value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation();
  const label = input.prompt?.trim() || input.id;
  if (input.type === "bool") {
    return (
      <Field className="flex-row items-center gap-2">
        <Switch checked={value === "true"} onCheckedChange={(checked) => onChange(String(checked))}><SwitchThumb /></Switch>
        <FieldLabel>{label}</FieldLabel>
      </Field>
    );
  }
  const items = input.choices.map((choice) => ({ value: choice, label: choice }));
  return (
    <Field>
      <FieldLabel>{input.required ? label : t("workflows.optional", { label })}</FieldLabel>
      {input.type === "choice" ? (
        <Select value={value || null} items={items} placeholder={t("workflows.choose")} onValueChange={(v) => typeof v === "string" && onChange(v)}>
          <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      ) : input.type === "text" ? (
        <Textarea rows={5} value={value} onChange={(e) => onChange(e.currentTarget.value)} />
      ) : (
        <Input value={value} autoComplete="off" spellCheck={input.type !== "path"} onChange={(e) => onChange(e.currentTarget.value)} />
      )}
    </Field>
  );
}
