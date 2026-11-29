import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";

/** Esforços de uma API compatível com OpenAI (`reasoning_effort`). */
export const OPENAI_EFFORTS = ["none", "minimal", "low", "medium", "high"] as const;
/** Esforços da API da Anthropic (`output_config.effort`) e das CLIs. */
export const CLAUDE_EFFORTS = ["low", "medium", "high", "xhigh", "max"] as const;

const DEFAULT = "default";

/**
 * O esforço de raciocínio de um modelo. **Padrão** não manda o campo e deixa o modelo decidir. Um valor salvo
 * que não está na lista (escrito à mão pela API) continua aparecendo.
 */
export function EffortSelect({ value, options, onChange, hint }: {
  value: string | null | undefined;
  options: readonly string[];
  onChange: (effort: string | null) => void;
  hint?: string;
}) {
  const { t } = useTranslation();
  const current = value || DEFAULT;
  const list = [DEFAULT, ...options, ...(value && !options.includes(value) ? [value] : [])];
  const label = (effort: string) => (effort === DEFAULT ? t("effortSelect.default") : effort);
  return (
    <Field>
      <FieldLabel>{t("effortSelect.label")}</FieldLabel>
      <Select value={current} onValueChange={(next) => typeof next === "string" && onChange(next === DEFAULT ? null : next)}
        items={list.map((effort) => ({ value: effort, label: label(effort) }))}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {list.map((effort) => <SelectItem key={effort} value={effort}>{label(effort)}</SelectItem>)}
        </SelectContent>
      </Select>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}
