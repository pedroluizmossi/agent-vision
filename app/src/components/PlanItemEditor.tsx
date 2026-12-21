// A edição de um item da proposta do assistente, antes de aprovar. O daemon troca só o item enviado e confere o plano
// inteiro; aqui ficam o formulário, o aceite do item, o texto de antes e a volta ao original.
import { useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectItemIndicator, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, ChevronRightIcon, PencilIcon, Undo2Icon } from "lucide-react";
import type { AssistantAction, PlannedWorkItem, PlanProposalFields } from "@/api";
import { planVersion, useAcceptPlanItem, useEditPlanItem } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { criteriaLines } from "@/lib/planned-work-assistant";

export type PlanOption = Pick<PlannedWorkItem, "id" | "title">;
interface ItemProps {
  action: AssistantAction;
  item: PlannedWorkItem;
}

export function PlanItemEditor({ options, ...props }: ItemProps & { options: PlanOption[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger aria-label={t("assistant.plan.editNamed", { name: props.item.title })}
        className="text-muted-fg hover:text-fg h-6 gap-1 border-transparent bg-transparent px-1.5 text-[11px] shadow-none">
        <PencilIcon aria-hidden className="size-3" />
        <span>{t("assistant.plan.edit")}</span>
      </DialogTrigger>
      {/* O cartão mora dentro do <form> do campo da conversa, e um formulário não cabe em outro: o diálogo sai dali. */}
      {createPortal(<>
        <DialogBackdrop />
        <DialogContent className="modal-md">
          <DialogTitle>{t("plannedWork.edit")}</DialogTitle>
          <DialogDescription>{t("assistant.plan.editHint")}</DialogDescription>
          {open && <EditorForm {...props} options={options} onSaved={() => setOpen(false)} />}
        </DialogContent>
      </>, document.body)}
    </Dialog>
  );
}

function EditorForm({ action, item, options, onSaved }: ItemProps & { options: PlanOption[]; onSaved: () => void }) {
  const { t } = useTranslation();
  // A versão de quando o formulário abriu: se a proposta mudar em outra janela, o daemon recusa em vez de sobrescrever.
  const [version] = useState(() => planVersion(action));
  const [title, setTitle] = useState(item.title);
  const [description, setDescription] = useState(item.description);
  const [criteria, setCriteria] = useState(item.criteria.join("\n"));
  const [dependencies, setDependencies] = useState(item.dependencies);
  const [review, setReview] = useState(item.review_required);
  const [integration, setIntegration] = useState(item.integration_required);
  const save = useEditPlanItem(action);
  const lines = criteriaLines(criteria);
  const canSave = !!title.trim() && lines.length > 0 && !save.isPending;
  const choices = options.map(({ id, title }) => ({ value: id, label: title }));
  return (
    <form className="flex min-h-0 flex-col gap-4" onSubmit={(event) => {
      event.preventDefault();
      // No React o evento sobe pelo portal: sem isto, salvar o item enviaria a mensagem da conversa.
      event.stopPropagation();
      if (!canSave) return;
      save.mutate({ item: item.id, edit: {
        version, title: title.trim(), description: description.trim(), criteria: lines, dependencies,
        review_required: review, integration_required: integration,
      } }, { onSuccess: onSaved });
    }}>
      <Field>
        <FieldLabel>{t("plannedWork.itemTitle")}</FieldLabel>
        <Input required value={title} onValueChange={setTitle} />
      </Field>
      <Field>
        <FieldLabel>{t("plannedWork.description")}</FieldLabel>
        <Textarea rows={5} value={description} onValueChange={setDescription} />
      </Field>
      <Field>
        <FieldLabel>{t("plannedWork.criteria")}</FieldLabel>
        <Textarea required rows={5} value={criteria} onValueChange={setCriteria} />
        <FieldDescription>{t("plannedWork.onePerLine")}</FieldDescription>
      </Field>
      {item.kind === "task" && (
        <Field>
          <FieldLabel>{t("plannedWork.dependencies")}</FieldLabel>
          <Select multiple items={choices} value={dependencies} disabled={choices.length === 0} onValueChange={setDependencies}>
            <SelectTrigger className="w-full"><SelectValue maxLabels={2} placeholder={t("plannedWork.noDependencies")} /></SelectTrigger>
            <SelectContent>
              {choices.map(({ value, label }) => <SelectItem key={value} value={value}>{label}<SelectItemIndicator /></SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
      )}
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={review} onCheckedChange={(value) => setReview(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireReview")}</FieldLabel>
      </Field>
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={integration} onCheckedChange={(value) => setIntegration(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireIntegration")}</FieldLabel>
      </Field>
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
      <div className="flex justify-end gap-2">
        <DialogClose disabled={save.isPending}>{t("projects.cancel")}</DialogClose>
        <Button type="submit" data-variant="solid" disabled={!canSave}>{t("plannedWork.save")}</Button>
      </div>
    </form>
  );
}

/** Aceitar um item trava o texto dele contra a revisão do assistente. Nada executa até aprovar a proposta. */
export function PlanItemAccept({ action, item, accepted }: ItemProps & { accepted: boolean }) {
  const { t } = useTranslation();
  const save = useAcceptPlanItem(action);
  return (
    <Button aria-pressed={accepted} disabled={save.isPending} aria-label={t("assistant.plan.acceptNamed", { name: item.title })}
      title={t(accepted ? "assistant.plan.acceptedHint" : "assistant.plan.acceptHint")}
      className={cx("h-6 gap-1 px-1.5 text-[11px] shadow-none",
        accepted ? "bg-completed/12 text-completed border-completed/30" : "text-muted-fg hover:text-fg border-line bg-transparent")}
      onClick={() => save.mutate({ item: item.id, accepted: !accepted },
        { onError: (e) => void toast.error(t("assistant.plan.acceptError"), { description: e.message }) })}>
      <CheckIcon aria-hidden className="size-3" />
      <span>{t(accepted ? "assistant.plan.accepted" : "assistant.plan.accept")}</span>
    </Button>
  );
}

/** Como o item era antes de mudar, só nos campos que mudaram: o texto do assistente que o usuário editou (e que
 *  pode voltar), ou o de antes da última revisão do assistente. */
export function PlanItemBefore({ action, item, original, edited, name }: ItemProps & {
  original: PlanProposalFields;
  edited: boolean;
  name: (id: string) => string;
}) {
  const { t } = useTranslation();
  const restore = useEditPlanItem(action);
  const flag = (value: boolean) => t(value ? "assistant.plan.yes" : "assistant.plan.no");
  const same = (a: string[], b: string[]) => a.length === b.length && a.every((value, index) => value === b[index]);
  const none = t("assistant.plan.none");
  const rows = [
    original.title !== item.title && [t("plannedWork.itemTitle"), original.title],
    original.description !== item.description && [t("plannedWork.description"), original.description || none],
    !same(original.criteria, item.criteria) && [t("plannedWork.criteria"), original.criteria.join("\n")],
    !same(original.dependencies, item.dependencies) && [t("plannedWork.dependencies"), original.dependencies.map(name).join(", ") || none],
    original.review_required !== item.review_required && [t("plannedWork.requireReview"), flag(original.review_required)],
    original.integration_required !== item.integration_required && [t("plannedWork.requireIntegration"), flag(original.integration_required)],
  ].filter((row) => row !== false);
  return (
    <Collapsible className="border-line rounded-lg border border-dashed px-2.5 py-1.5 text-[11px]">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex items-center gap-1">
          <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
          {t(edited ? "assistant.plan.before" : "assistant.plan.beforeRevision")}
        </CollapsibleTrigger>
        {edited && action.state === "pending" && (
          <Button disabled={restore.isPending} aria-label={t("assistant.plan.restoreNamed", { name: item.title })}
            className="text-muted-fg hover:text-fg h-6 gap-1 border-transparent bg-transparent px-1.5 text-[11px] shadow-none"
            onClick={() => restore.mutate({ item: item.id, edit: {
              version: planVersion(action), title: original.title, description: original.description, criteria: original.criteria,
              dependencies: original.dependencies, review_required: original.review_required, integration_required: original.integration_required,
            } }, { onError: (e) => void toast.error(t("assistant.plan.restoreError"), { description: e.message }) })}>
            <Undo2Icon aria-hidden className="size-3" />
            <span>{t("assistant.plan.restore")}</span>
          </Button>
        )}
      </div>
      <CollapsiblePanel>
        <dl className="space-y-1.5 pt-1.5">
          {rows.map(([label, value]) => (
            <div key={label}>
              <dt className="text-muted-fg font-medium">{label}</dt>
              <dd className="text-fg/90 whitespace-pre-wrap">{value}</dd>
            </div>
          ))}
        </dl>
      </CollapsiblePanel>
    </Collapsible>
  );
}
