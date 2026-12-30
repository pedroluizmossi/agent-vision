import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { WorkflowInput } from "@/api";

/** As entradas de um workflow: ao rodar, num agendamento e no gatilho de um bot. `hint`: o que dizer embaixo dos campos de texto. */
export function WorkflowInputFields({ inputs, values, hint, onChange }: {
  inputs: readonly WorkflowInput[];
  values: Record<string, string>;
  hint?: string;
  onChange: (values: Record<string, string>) => void;
}) {
  return inputs.map((input) => (
    <InputField key={input.id} input={input} value={values[input.id] ?? ""} hint={hint} onChange={(value) => onChange({ ...values, [input.id]: value })} />
  ));
}

function InputField({ input, value, hint, onChange }: { input: WorkflowInput; value: string; hint?: string; onChange: (value: string) => void }) {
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
      {hint && input.type !== "choice" && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}
