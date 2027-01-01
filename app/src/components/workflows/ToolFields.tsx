import { useTranslation } from "react-i18next";
import type { WorkflowTool } from "@/api";
import { AreaRow, ChoiceRow, TextRow } from "@/components/workflows/fields";
import { useWorkflowTools } from "@/lib/daemon/workflows";
import { fieldText, type StepDoc } from "@/lib/workflow-doc";

type Schema = NonNullable<WorkflowTool["inputSchema"]["properties"]>[string];

/** O valor como o YAML deve guardar: número e verdadeiro/falso sem aspas quando a ferramenta os pede assim. */
function typedValue(text: string, schema: Schema | undefined): unknown {
  if (text === "") return undefined;
  if ((schema?.type === "integer" || schema?.type === "number") && /^-?\d+(\.\d+)?$/.test(text)) return Number(text);
  if (schema?.type === "boolean" && (text === "true" || text === "false")) return text === "true";
  return text;
}

/** "1.0" e "1" são o mesmo número: o campo guarda o que foi digitado, senão o zero some a caminho de "1.05". */
const sameNumber = (draft: string, value: string) => draft === value || (draft.trim() !== "" && value !== "" && Number(draft) === Number(value));

/** Um passo que chama a ferramenta de um plugin: qual, e um campo para cada argumento que ela descreve. */
export function ToolFields({ step, refs, set, setInput }: {
  step: StepDoc;
  refs: readonly string[];
  set: (fields: Record<string, unknown>) => void;
  setInput: (key: string, value: unknown) => void;
}) {
  const { t } = useTranslation();
  const listed = useWorkflowTools(true);
  const name = fieldText(step.fields, "tool") ?? "";
  const tool = listed.data?.tools.find((item) => item.name === name);
  const inputs = (typeof step.fields.inputs === "object" && step.fields.inputs !== null && !Array.isArray(step.fields.inputs)
    ? step.fields.inputs
    : {}) as Record<string, unknown>;
  const properties = tool?.inputSchema.properties ?? {};
  const keys = [...new Set([...Object.keys(properties), ...Object.keys(inputs)])];
  const put = (key: string, text: string) => setInput(key, typedValue(text, properties[key]));
  return (
    <>
      <ChoiceRow
        label={t("workflows.field.tool")}
        value={name}
        placeholder={t(listed.isPending ? "workflows.loading" : "workflows.choose")}
        choices={(listed.data?.tools ?? []).map((item) => ({ value: item.name, label: item.name }))}
        hint={tool?.description ?? (listed.isSuccess && listed.data.tools.length === 0 ? t("workflows.editor.noTools") : undefined)}
        onChange={(value) => set({ tool: value, inputs: undefined })}
      />
      {listed.isError && <p role="alert" className="text-failed text-xs">{listed.error.message}</p>}
      {(listed.data?.skipped ?? []).length > 0 && (
        <ul aria-label={t("workflows.editor.skippedTools")} className="text-muted-fg flex flex-col gap-0.5 text-xs">
          {listed.data!.skipped.map((item, i) => <li key={i}>{item.tool ?? item.source.replace(/^plugin:/, "")}: {item.reason}</li>)}
        </ul>
      )}
      {keys.map((key) => {
        const value = inputs[key];
        // Lista ou mapa escrito à mão não cabe num campo de texto: fica no YAML.
        if (typeof value === "object" && value !== null) return <p key={key} className="text-muted-fg text-xs">{t("workflows.editor.onlyYaml", { fields: key })}</p>;
        const schema = properties[key];
        const label = tool?.inputSchema.required?.includes(key) ? key : t("workflows.optional", { label: key });
        const shown = value === undefined ? "" : String(value);
        const choices = schema?.enum?.map((option) => ({ value: String(option), label: String(option) }));
        return choices
          ? <ChoiceRow key={key} label={label} value={shown} choices={choices} placeholder={t("workflows.choose")} hint={schema?.description} onChange={(text) => put(key, text)} />
          : <AreaRow key={key} label={label} rows={2} value={shown} hint={schema?.description} references={refs}
              same={schema?.type === "number" || schema?.type === "integer" ? sameNumber : undefined} onChange={(text) => put(key, text)} />;
      })}
      <TextRow label={t("workflows.field.timeout")} value={fieldText(step.fields, "timeout") ?? ""} placeholder="1m" onChange={(value) => set({ timeout: value || undefined })} />
    </>
  );
}
