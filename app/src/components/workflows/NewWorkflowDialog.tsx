import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { api, type WorkflowInfo } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { useCreateWorkflow, useWorkflowTemplates } from "@/lib/daemon/workflows";
import { setIn } from "@/lib/workflow-doc";
import { freeTitle, workflowName, workflowTitle } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";

/** Cria um workflow de um modelo, ou uma cópia de `from`, e abre o editor. Nunca substitui um que já existe. */
export function NewWorkflowDialog({ from, taken, onClose }: { from?: WorkflowInfo; taken: readonly string[]; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const templates = useWorkflowTemplates(i18n.resolvedLanguage === "en" ? "en" : "pt", !from);
  const create = useCreateWorkflow();
  const [picked, setPicked] = useState("blank");
  const [typed, setTyped] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const template = templates.data?.find((item) => item.id === picked);
  const base = from ? t("workflows.copyOf", { name: workflowTitle(from) }) : template?.title ?? "";
  // Sem nome digitado, vale o do modelo escolhido, já livre.
  const title = typed ?? (base && freeTitle(base, taken));
  const name = workflowName(title);
  const problem = typed === null ? null : name === "" ? "workflows.name.empty" : taken.includes(name) ? "workflows.name.taken" : null;
  const ready = name !== "" && !taken.includes(name) && (!!from || !!template) && !create.isPending && !reading;

  const submit = async () => {
    if (!ready) return;
    setError(null);
    setReading(true);
    try {
      const source = from ? (await api.workflow(from.name)).source : template!.source;
      const created = await create.mutateAsync({ name, source: setIn(source, ["title"], title.trim()) });
      onClose();
      void navigate({ to: "/workflows/$name", params: { name: created.name }, search: (s) => validateRootSearch(s) });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setReading(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-md gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{from ? t("workflows.duplicateTitle", { name: workflowTitle(from) }) : t("workflows.new")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{from ? t("workflows.duplicateText") : t("workflows.newText")}</DialogDescription>
        </div>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); void submit(); }}>
          {!from && (templates.isError ? (
            <p role="alert" className="text-failed text-sm">{templates.error.message}</p>
          ) : templates.isPending ? (
            <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workflows.loading")}</p>
          ) : (
            <RadioGroup aria-label={t("workflows.startFrom")} value={picked} onValueChange={(value) => typeof value === "string" && setPicked(value)}
              className="grid gap-2 sm:grid-cols-2">
              {(templates.data ?? []).map((item) => (
                <label key={item.id} className="border-line has-[[data-checked]]:border-primary flex cursor-pointer items-start gap-2 rounded-lg border p-3 text-sm">
                  <Radio value={item.id} aria-label={item.title} className="mt-0.5"><RadioIndicator /></Radio>
                  <span className="flex min-w-0 flex-col gap-0.5">
                    <span className="font-medium">{item.title}</span>
                    <span className="text-muted-fg text-xs">{item.description}</span>
                  </span>
                </label>
              ))}
            </RadioGroup>
          ))}
          <Field invalid={problem !== null}>
            <FieldLabel>{t("workflows.name")}</FieldLabel>
            <Input value={title} maxLength={100} autoComplete="off" onChange={(e) => setTyped(e.currentTarget.value)} />
            {problem ? <FieldError match>{t(problem)}</FieldError> : <FieldDescription>{t("workflows.name.file", { file: `${name || "…"}.yaml` })}</FieldDescription>}
          </Field>
          {error && <p role="alert" className="text-failed text-sm wrap-anywhere">{error}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("workflows.cancel")}</DialogClose>
            <Button type="submit" className={PRIMARY} disabled={!ready}>{t(from ? "workflows.duplicateConfirm" : "workflows.create")}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
