import { useTranslation } from "react-i18next";
import { PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Edit } from "@/components/workflows/StepInspector";
import { AreaRow, ChoiceRow, CommitRow, TextRow, sameLines } from "@/components/workflows/fields";
import { addInput, freeId, removeInput, renameInput, setIn, setInput, type InputDoc, type WorkflowDoc } from "@/lib/workflow-doc";

const INPUT_TYPES = ["text", "string", "path", "choice", "bool"] as const;

/** O que vale para o workflow inteiro: nome, descrição, limites e as entradas que ele pede ao rodar. */
export function WorkflowSettings({ doc, onEdit }: { doc: WorkflowDoc; onEdit: (edit: Edit) => void }) {
  const { t } = useTranslation();
  const put = (...path: (string | number)[]) => (value: string) => onEdit((source) => setIn(source, path, value === "" ? undefined : value));
  const add = () => onEdit((source) => addInput(source, {
    id: freeId(doc.inputs.map((input) => input.id), t("workflows.input.newId")), prompt: t("workflows.input.newPrompt"), type: "text", required: true,
  }));
  return (
    <section aria-label={t("workflows.editor.settings")} className="flex flex-col gap-4">
      <div>
        <h2 className="text-sm font-semibold">{t("workflows.editor.settings")}</h2>
        <p className="text-muted-fg text-xs">{t("workflows.editor.pickStep")}</p>
      </div>
      <TextRow label={t("workflows.name")} value={doc.title} onChange={put("title")} />
      <AreaRow label={t("workflows.field.description")} rows={3} value={doc.description} onChange={put("description")} />
      <div className="grid grid-cols-2 items-start gap-3">
        <TextRow label={t("workflows.field.maxDuration")} value={doc.maxDuration} placeholder="60m" onChange={put("limits", "max_duration")} />
        <ChoiceRow label={t("workflows.field.maxParallel")} value={doc.maxParallel || "2"} choices={["1", "2", "3", "4"].map((n) => ({ value: n, label: n }))}
          onChange={(value) => onEdit((source) => setIn(source, ["limits", "max_parallel"], Number(value)))} />
      </div>
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-sm font-medium">{t("workflows.inputs")}</h3>
          <Button onClick={add}><PlusIcon aria-hidden className="size-4" /> {t("workflows.input.add")}</Button>
        </div>
        {doc.inputs.length === 0 ? (
          <p className="text-muted-fg text-xs">{t("workflows.input.none")}</p>
        ) : (
          <ul aria-label={t("workflows.inputs")} className="flex flex-col gap-3">
            {doc.inputs.map((input, i) => <InputEditor key={i} input={input} index={i} onEdit={onEdit} />)}
          </ul>
        )}
      </div>
    </section>
  );
}

function InputEditor({ input, index, onEdit }: { input: InputDoc; index: number; onEdit: (edit: Edit) => void }) {
  const { t } = useTranslation();
  const set = (key: string, value: unknown) => onEdit((source) => setIn(source, ["inputs", index, key], value));
  const setMany = (fields: Record<string, unknown>) => onEdit((source) => setInput(source, index, fields));
  const name = input.prompt || input.id;
  return (
    <li aria-label={name} className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <TextRow label={t("workflows.input.prompt")} value={input.prompt} onChange={(value) => set("prompt", value || undefined)} />
      <div className="grid grid-cols-2 items-start gap-3">
        <CommitRow label={t("workflows.input.id")} value={input.id} onCommit={(id) => onEdit((source) => renameInput(source, index, id))} />
        <ChoiceRow label={t("workflows.input.type")} value={input.type} choices={INPUT_TYPES.map((value) => ({ value, label: t(`workflows.inputType.${value}`) }))}
          onChange={(value) => setMany({
            type: value,
            ...(value !== "choice" ? { choices: undefined } : {}),
            ...(value === "bool" && input.default !== "true" && input.default !== "false" ? { default: undefined } : {}),
          })} />
      </div>
      {input.type === "choice" && (
        <AreaRow label={t("workflows.input.choices")} rows={3} value={input.choices.join("\n")} same={sameLines}
          onChange={(value) => set("choices", value.split("\n").map((line) => line.trim()).filter(Boolean))} />
      )}
      {input.type !== "bool" && (
        <TextRow label={t("workflows.input.default")} value={input.default} onChange={(value) => set("default", value || undefined)} />
      )}
      <div className="flex items-center justify-between gap-2">
        <Field className="flex-row items-center gap-2">
          <Switch checked={input.required} onCheckedChange={(on) => set("required", on)}><SwitchThumb /></Switch>
          <FieldLabel>{t("workflows.input.required")}</FieldLabel>
        </Field>
        <Button aria-label={t("workflows.input.remove", { name })} title={t("workflows.input.remove", { name })} onClick={() => onEdit((source) => removeInput(source, index))}>
          <Trash2Icon aria-hidden className="size-4" />
        </Button>
      </div>
    </li>
  );
}
