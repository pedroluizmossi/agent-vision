import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { WorkflowInputFields } from "@/components/workflows/WorkflowInputFields";
import { useWorkflows } from "@/lib/daemon/workflows";
import { initialInputs, workflowTitle } from "@/lib/workflows";

/** Qual workflow rodar sozinho e com que entradas: num agendamento e no gatilho de um bot. */
export function WorkflowPicker({ name, inputs, problem, inputsProblem, hint, onChange }: {
  name: string;
  inputs: Record<string, string>;
  problem?: string;
  inputsProblem?: string;
  hint?: string;
  onChange: (name: string, inputs: Record<string, string>) => void;
}) {
  const { t } = useTranslation();
  const workflows = useWorkflows();
  const list = workflows.data ?? [];
  const chosen = list.find((w) => w.name === name);
  const items = list.map((w) => ({ value: w.name, label: workflowTitle(w) }));
  // O que foi apagado continua à vista: a pessoa precisa saber qual era.
  if (name && workflows.data && !chosen) items.push({ value: name, label: name });
  const text = problem ?? (name && workflows.data && !chosen ? t("workflows.pick.missing") : chosen?.errors.length ? t("workflows.pick.broken") : undefined);
  return (
    <>
      <Field invalid={text ? true : undefined}>
        <FieldLabel>{t("workflows.pick.label")}</FieldLabel>
        <Select value={name || null} items={items} placeholder={t("workflows.pick.choose")}
          onValueChange={(v) => {
            const next = list.find((w) => w.name === v);
            if (next) onChange(next.name, initialInputs(next.inputs));
          }}>
          <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
        {text ? <FieldDescription className="text-failed">{text}</FieldDescription>
          : workflows.data?.length === 0 && <FieldDescription>{t("workflows.pick.none")}</FieldDescription>}
      </Field>
      {chosen && <WorkflowInputFields inputs={chosen.inputs} values={inputs} hint={hint} onChange={(values) => onChange(chosen.name, values)} />}
      {inputsProblem && <p role="alert" className="text-failed text-sm">{inputsProblem}</p>}
    </>
  );
}
