import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { PlusIcon, XIcon } from "lucide-react";
import { MAX_NEW_WORK_ITEMS } from "@/lib/planned-work-assistant";
import { defineControl } from "@/lib/control-actions";

const removeAction = defineControl("plannedWorkChildren.remove", "plannedWork.children.remove");
const addAction = defineControl("plannedWorkChildren.add", "contextMenu.actions");


export interface WorkChildDraft {
  key: number;
  kind: "feature" | "task";
  title: string;
  description: string;
  criteria: string;
  children: WorkChildDraft[];
}

interface ChildrenProps {
  kind: WorkChildDraft["kind"];
  items: WorkChildDraft[];
  onChange: (items: WorkChildDraft[]) => void;
  makeChild: (kind: WorkChildDraft["kind"]) => WorkChildDraft;
  full: boolean;
}
export function PlannedWorkChildren({ kind, items, onChange, makeChild, full }: Omit<ChildrenProps, "kind"> & { kind: "epic" | "feature" }) {
  const { t } = useTranslation();
  const epic = kind === "epic";
  return (
    <fieldset className="border-line flex min-w-0 flex-col gap-3 border-t pt-3">
      <legend className="pe-2 text-sm font-semibold">{t("plannedWork.children.title")}</legend>
      <p className="text-muted-fg text-xs">{t(epic ? "plannedWork.children.epicHint" : "plannedWork.children.featureHint")}</p>
      <ChildList kind={epic ? "feature" : "task"} items={items} onChange={onChange} makeChild={makeChild} full={full} />
      {full && <p role="status" className="text-muted-fg text-xs">{t("plannedWork.children.limit", { count: MAX_NEW_WORK_ITEMS })}</p>}
    </fieldset>
  );
}

function ChildList({ kind, items, onChange, makeChild, full }: ChildrenProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-3">
      {items.map((item, index) => {
        const label = t(kind === "feature" ? "plannedWork.children.newFeature" : "plannedWork.children.newTask", { number: index + 1 });
        const patch = (fields: Partial<WorkChildDraft>) =>
          onChange(items.map((candidate) => candidate.key === item.key ? { ...candidate, ...fields } : candidate));
        return (
          <fieldset key={item.key} className="border-line flex min-w-0 flex-col gap-2 rounded-lg border px-3 pb-3">
            <legend className="max-w-full truncate px-1 text-xs font-semibold">{label}</legend>
            <div className="flex items-end gap-2">
              <Field className="min-w-0 flex-1">
                <FieldLabel>{t("plannedWork.itemTitle")}</FieldLabel>
                <Input required value={item.title} onValueChange={(title) => patch({ title })} />
              </Field>
              <Button aria-label={t("plannedWork.children.remove", { item: label })}
                {...removeAction.button(() => onChange(items.filter(({ key }) => key !== item.key)))}><XIcon aria-hidden /></Button>
            </div>
            <Field>
              <FieldLabel>{t("plannedWork.description")}</FieldLabel>
              <Textarea rows={2} value={item.description} onValueChange={(description) => patch({ description })} />
            </Field>
            <Field>
              <FieldLabel>{t("plannedWork.criteria")}</FieldLabel>
              <Textarea rows={2} placeholder={t("plannedWork.onePerLine")} value={item.criteria} onValueChange={(criteria) => patch({ criteria })} />
            </Field>
            {kind === "feature" && <ChildList kind="task" items={item.children} onChange={(children) => patch({ children })}
              makeChild={makeChild} full={full} />}
          </fieldset>
        );
      })}
      <Button className="self-start" {...addAction.button(() => onChange([...items, makeChild(kind)]), { disabled: full })}>
        <PlusIcon aria-hidden /> {t(kind === "feature" ? "plannedWork.children.addFeature" : "plannedWork.children.addTask")}
      </Button>
    </div>
  );
}
