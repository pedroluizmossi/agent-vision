import { useTranslation } from "react-i18next";
import { ArrowLeftIcon, ArrowRightIcon, CheckIcon, ChevronDownIcon, CodeIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { AGENT_LABEL, type AgentKind, type ModelLevel } from "@/api";
import { ModelFields } from "@/components/ModelFields";
import { STEP_ICON } from "@/components/workflows/WorkflowCanvas";
import { MachineFields, MachineModelFields, useStepMachine } from "@/components/workflows/MachineFields";
import { AreaRow, ChoiceRow, CommitRow, TextRow, sameLines, type Choice } from "@/components/workflows/fields";
import { ToolFields } from "@/components/workflows/ToolFields";
import { useAgents, usePresets } from "@/lib/daemon";
import { MODEL_LEVELS } from "@/lib/daemon/model-levels";
import {
  fieldText, isGraph, moveStep, needsOf, references, removeStep, renameStep, setIn, setNeeds, setStep, setStepInput, stepsBefore, type StepDoc, type WorkflowDoc,
} from "@/lib/workflow-doc";
import { stepWrites } from "@/lib/workflow-machine";
import { PlainButton } from "@/components/PlainButton";

/** Uma mudança no YAML: recebe o texto de agora e devolve o novo. */
export type Edit = (source: string) => string;

/** Como o YAML escreve cada CLI, e as outras formas que ele aceita. */
const CLI_NAME: Record<AgentKind, string> = { claude_code: "claude", codex: "codex", omp: "omp", agy: "antigravity" };
const cliOf = (name: string | undefined): AgentKind | undefined =>
  (Object.keys(CLI_NAME) as AgentKind[]).find((kind) => name === kind || name === CLI_NAME[kind]);

const REDUCE_OPS = ["concat", "collect", "merge", "count", "pick", "template", "filter"] as const;

/** Os campos do passo escolhido. O que tem estrutura demais para um campo (schema, saídas, novas tentativas) é do YAML. */
export function StepInspector({ doc, step, onEdit, onSelect, onReveal }: {
  doc: WorkflowDoc;
  step: StepDoc;
  onEdit: (edit: Edit) => void;
  onSelect: (index: number | null) => void;
  onReveal: (line: number) => void;
}) {
  const { t } = useTranslation();
  const { index } = step;
  const Icon = STEP_ICON[step.type];
  const field = (key: string) => fieldText(step.fields, key) ?? "";
  const set = (fields: Record<string, unknown>) => onEdit((source) => setStep(source, index, fields));
  const put = (key: string) => (value: string) => set({ [key]: value === "" ? undefined : value });
  const refs = references(doc, index);
  const ordered = !isGraph(doc.steps);
  const move = (to: number) => {
    onEdit((source) => moveStep(source, index, to));
    onSelect(to);
  };
  const onlyYaml = ["outputs", "retry", "defaults", "output"].filter((key) => step.fields[key] !== undefined && (key !== "output" || !simpleOutput(step)));
  return (
    <section aria-label={t("workflows.editor.stepFields", { name: step.label })} className="flex flex-col gap-4">
      <header className="flex items-center gap-2">
        <Icon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="min-w-0 flex-1 truncate text-sm font-semibold">{step.label || t("workflows.editor.noId")}</h2>
        {ordered && doc.steps.length > 1 && (
          <>
            <Button aria-label={t("workflows.editor.earlier")} title={t("workflows.editor.earlier")} disabled={index === 0} onClick={() => move(index - 1)}>
              <ArrowLeftIcon aria-hidden className="size-4" />
            </Button>
            <Button aria-label={t("workflows.editor.later")} title={t("workflows.editor.later")} disabled={index === doc.steps.length - 1} onClick={() => move(index + 1)}>
              <ArrowRightIcon aria-hidden className="size-4" />
            </Button>
          </>
        )}
        <Button aria-label={t("workflows.editor.seeYaml")} title={t("workflows.editor.seeYaml")} onClick={() => onReveal(step.line)}>
          <CodeIcon aria-hidden className="size-4" />
        </Button>
        <Button aria-label={t("workflows.editor.removeStep")} title={t("workflows.editor.removeStep")} className="text-failed"
          onClick={() => {
            onEdit((source) => removeStep(source, index));
            onSelect(null);
          }}>
          <Trash2Icon aria-hidden className="size-4" />
        </Button>
      </header>
      <TextRow label={t("workflows.field.name")} value={field("name")} onChange={put("name")} />
      {step.type === "agent" && <AgentFields doc={doc} step={step} refs={refs} set={set} put={put} />}
      {step.type === "agent" && (
        <ReviewFields step={step} refs={refs} set={set}
          // Campo a campo: gravar o `review` inteiro apagaria os comentários e juntaria o texto de várias linhas numa só.
          patch={(fields) => onEdit((source) => Object.entries(fields).reduce((next, [key, value]) => setIn(next, ["steps", index, "review", key], value), source))} />
      )}
      {step.type === "confirm" && (
        <>
          <AreaRow label={t("workflows.field.message")} rows={4} value={field("message")} references={refs} onChange={put("message")} />
          <ChoiceRow label={t("workflows.field.reviews")} value={field("reviews") || "none"} hint={t("workflows.field.reviewsHint")}
            choices={[{ value: "none", label: t("workflows.field.reviewsNone") }, ...stepsBefore(doc.steps, index).filter((s) => s.type === "agent" && s.id).map((s) => ({ value: s.id, label: s.label }))]}
            onChange={(value) => set({ reviews: value === "none" ? undefined : value })} />
        </>
      )}
      {step.type === "tool" && (
        <ToolFields step={step} refs={refs} set={set} setInput={(key, value) => onEdit((source) => setStepInput(source, index, key, value))} />
      )}
      {step.type === "reduce" && <ReduceFields step={step} set={set} put={put} />}
      {(step.type === "http" || step.type === "command" || step.type === "unknown") && (
        <p className="text-muted-fg text-sm">{t(step.type === "unknown" ? "workflows.editor.unknownType" : "workflows.editor.notHere")}</p>
      )}
      <Needs doc={doc} step={step} onEdit={onEdit} />
      <Collapsible defaultOpen={["when", "for_each", "on_error"].some((key) => step.fields[key] !== undefined)}>
        <CollapsibleTrigger className="group text-muted-fg hover:text-fg h-auto w-fit gap-1 border-transparent bg-transparent p-0 text-xs shadow-none">
          {t("workflows.editor.more")}
          <ChevronDownIcon aria-hidden className="size-3.5 transition-transform group-aria-expanded:rotate-180 motion-reduce:transition-none" />
        </CollapsibleTrigger>
        <CollapsiblePanel>
          <div className="flex flex-col gap-4 pt-3">
            <CommitRow label={t("workflows.field.id")} value={step.id} hint={t("workflows.field.idHint")} onCommit={(id) => onEdit((source) => renameStep(source, index, id))} />
            <TextRow label={t("workflows.field.when")} value={field("when")} hint={t("workflows.field.whenHint")} onChange={put("when")} />
            {step.type === "agent" && (
              <>
                <TextRow label={t("workflows.field.forEach")} value={field("for_each")} hint={t("workflows.field.forEachHint")}
                  onChange={(value) => set(value === ""
                    ? { for_each: undefined, max_items: undefined, parallel: undefined, on_item_error: undefined, item_id: undefined, item_needs: undefined }
                    : { for_each: value, max_items: step.fields.max_items ?? 10 })} />
                {step.fields.for_each !== undefined && (
                  <div className="grid grid-cols-2 items-start gap-3">
                    <TextRow label={t("workflows.field.maxItems")} value={field("max_items")} onChange={(value) => set({ max_items: numberOr(value) })} />
                    <TextRow label={t("workflows.field.parallel")} value={field("parallel")} placeholder="1" onChange={(value) => set({ parallel: numberOr(value) })} />
                    <TextRow label={t("workflows.field.itemId")} value={field("item_id")} hint={t("workflows.field.itemIdHint")} onChange={put("item_id")} />
                    <TextRow label={t("workflows.field.itemNeeds")} value={field("item_needs")} hint={t("workflows.field.itemNeedsHint")} onChange={put("item_needs")} />
                  </div>
                )}
              </>
            )}
            {step.type !== "confirm" && (
              <ChoiceRow label={t("workflows.field.onError")} value={field("on_error") || "fail"}
                choices={["fail", "continue"].map((value) => ({ value, label: t(`workflows.onError.${value}`) }))}
                onChange={(value) => set({ on_error: value === "fail" ? undefined : value })} />
            )}
            {onlyYaml.length > 0 && (
              <p className="text-muted-fg text-xs">
                {t("workflows.editor.onlyYaml", { fields: onlyYaml.join(", ") })}{" "}
                <PlainButton className="text-primary underline" onClick={() => onReveal(step.line)}>{t("workflows.editor.seeYaml")}</PlainButton>
              </p>
            )}
          </div>
        </CollapsiblePanel>
      </Collapsible>
    </section>
  );
}

const numberOr = (value: string) => (value.trim() === "" ? undefined : /^\d+$/.test(value.trim()) ? Number(value) : value);

/** O `output` que o campo de formato dá conta de mostrar: texto ou JSON sem schema nem ajustes. */
const simpleOutput = (step: StepDoc) => {
  const output = step.fields.output;
  return output === undefined || (typeof output === "object" && output !== null && Object.keys(output).every((key) => key === "format"));
};

type Set = (fields: Record<string, unknown>) => void;
type Put = (key: string) => (value: string) => void;

/** Um passo de agent: em que máquina, quem faz, com que acesso, em que pasta e o pedido. */
function AgentFields({ doc, step, refs, set, put }: { doc: WorkflowDoc; step: StepDoc; refs: readonly string[]; set: Set; put: Put }) {
  const { t } = useTranslation();
  const agents = useAgents().data ?? [];
  const presets = usePresets().data ?? [];
  const at = useStepMachine(step);
  const { offer } = at;
  const field = (key: string) => fieldText(step.fields, key);
  const [level, agent, preset] = [field("level"), field("agent"), field("preset")];
  const kind = cliOf(agent);
  const who = level ? `level:${level}` : agent ? `agent:${kind ? CLI_NAME[kind] : agent}` : preset ? `preset:${preset}` : "";
  const choices: Choice[] = [
    // O nível que sai de cada item do laço só se escreve no YAML; aqui ele ao menos tem nome.
    ...(level?.includes("{{") ? [{ value: who, label: t("workflows.editor.levelByItem") }] : []),
    ...MODEL_LEVELS.map((name: ModelLevel) => ({ value: `level:${name}`, label: t("workflows.who.level", { level: t(`levels.${name}`) }) })),
    ...(offer ? offer.agents.map((a) => a.kind) : (Object.keys(CLI_NAME) as AgentKind[])).map((name) => ({ value: `agent:${CLI_NAME[name]}`, label: AGENT_LABEL[name] })),
    ...(offer?.presets ?? presets).map((p) => ({ value: `preset:${p.name}`, label: t("workflows.who.preset", { name: p.name }) })),
  ];
  // O que a máquina não tem continua escolhido, com o motivo: quem troca é a pessoa.
  if (offer && who && !level && !choices.some((c) => c.value === who)) {
    choices.push({ value: who, label: t("workflows.machine.notThere", { name: kind ? AGENT_LABEL[kind] : agent ?? t("workflows.who.preset", { name: preset }), machine: at.machine?.name }) });
  }
  const permission = stepWrites(step.fields) ? "full" : field("permission") ?? "read-only";
  const folder = field("worktree") ?? "auto";
  const folders = ["auto", "true", "false"].filter((value) => !at.value || value !== "false" || folder === "false");
  const folderHint = ["true", "false"].includes(folder) ? folder : "auto";
  const json = (step.fields.output as { format?: unknown } | undefined)?.format === "json";
  return (
    <>
      <MachineFields doc={doc} step={step} at={at} set={set} />
      <ChoiceRow label={t("workflows.field.who")} value={who} choices={choices} placeholder={t("workflows.choose")} hint={level ? t("workflows.field.whoHint") : undefined}
        onChange={(value) => {
          const [key, ...rest] = value.split(":");
          // Nível, CLI e preset são formas diferentes de dizer quem faz: escolher uma tira as outras.
          set({ level: undefined, agent: undefined, preset: undefined, model: undefined, effort: undefined, [key!]: rest.join(":") });
        }} />
      {kind && offer && <MachineModelFields offer={offer} agent={kind} model={field("model") ?? ""} effort={field("effort") ?? ""} set={set} />}
      {kind && !offer && (
        <div className="grid grid-cols-2 gap-3">
          <ModelFields agent={kind} enabled={agents.find((a) => a.kind === kind)?.available ?? false} model={field("model") ?? null} effort={field("effort") ?? null}
            onModelChange={(model) => set({ model: model ?? undefined, effort: undefined })} onEffortChange={(effort) => set({ effort: effort ?? undefined })} />
        </div>
      )}
      <ChoiceRow label={t("workflows.field.permission")} value={permission}
        choices={["read-only", "full"].map((value) => ({ value, label: t(`workflows.permission.${value}`) }))}
        hint={t(`workflows.permissionHint.${permission === "full" ? "full" : "read-only"}`)}
        onChange={(value) => set({ permission: value })} />
      <ChoiceRow label={t("workflows.field.folder")} value={folder} choices={folders.map((value) => ({ value, label: t(`workflows.folder.${value}`) }))}
        hint={t(at.value ? (folder === "false" && permission === "full" ? "workflows.machine.folderNo" : permission === "full" ? "workflows.machine.folder" : "workflows.machine.folderRead") : `workflows.folderHint.${folderHint}`)}
        onChange={(value) => set({ worktree: value === "auto" ? undefined : value === "true" })} />
      <AreaRow label={t("workflows.field.prompt")} rows={9} value={field("prompt") ?? ""} references={refs} onChange={put("prompt")} />
      <div className="grid grid-cols-2 items-start gap-3">
        <TextRow label={t("workflows.field.timeout")} value={field("timeout") ?? ""} placeholder="10m" onChange={put("timeout")} />
        {simpleOutput(step) && (
          <ChoiceRow label={t("workflows.field.output")} value={json ? "json" : "text"} choices={["text", "json"].map((value) => ({ value, label: t(`workflows.output.${value}`) }))}
            onChange={(value) => set({ output: value === "json" ? { format: "json" } : undefined })} />
        )}
      </div>
    </>
  );
}

/** Quem confere o trabalho antes de o passo acabar: outro agent, você ou os dois. */
function ReviewFields({ step, refs, set, patch }: { step: StepDoc; refs: readonly string[]; set: Set; patch: Set }) {
  const { t } = useTranslation();
  const presets = usePresets().data ?? [];
  const review = step.fields.review && typeof step.fields.review === "object" ? (step.fields.review as Record<string, unknown>) : undefined;
  const field = (key: string) => (review ? fieldText(review, key) : undefined);
  const [level, agent, preset] = [field("level"), field("agent"), field("preset")];
  const kind = cliOf(agent);
  const byAgent = Boolean(level || agent || preset);
  const who = !review ? "none" : level ? `level:${level}` : agent ? `agent:${kind ? CLI_NAME[kind] : agent}` : preset ? `preset:${preset}` : "me";
  const change = (fields: Record<string, unknown>) =>
    review ? patch(fields) : set({ review: Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== undefined)) });
  const choices: Choice[] = [
    { value: "none", label: t("workflows.review.none") },
    { value: "me", label: t("workflows.review.me") },
    ...(level?.includes("{{") ? [{ value: who, label: t("workflows.editor.levelByItem") }] : []),
    ...MODEL_LEVELS.map((name: ModelLevel) => ({ value: `level:${name}`, label: t("workflows.who.level", { level: t(`levels.${name}`) }) })),
    ...(Object.keys(CLI_NAME) as AgentKind[]).map((name) => ({ value: `agent:${CLI_NAME[name]}`, label: AGENT_LABEL[name] })),
    ...presets.map((p) => ({ value: `preset:${p.name}`, label: t("workflows.who.preset", { name: p.name }) })),
  ];
  return (
    <>
      <ChoiceRow label={t("workflows.field.review")} value={who} choices={choices} hint={t(byAgent ? "workflows.review.agentHint" : "workflows.review.hint")}
        onChange={(value) => {
          if (value === "none") return set({ review: undefined });
          if (value === "me") return set({ review: { confirm: true } });
          const [key, ...rest] = value.split(":");
          change({ level: undefined, agent: undefined, preset: undefined, model: undefined, effort: undefined, [key!]: rest.join(":"), confirm: byAgent ? review?.confirm : undefined });
        }} />
      {byAgent && (
        <>
          <ChoiceRow label={t("workflows.review.after")} value={field("confirm") === "true" ? "me" : "go"}
            choices={["go", "me"].map((value) => ({ value, label: t(`workflows.review.after.${value}`) }))}
            onChange={(value) => change({ confirm: value === "me" ? true : undefined })} />
          <div className="grid grid-cols-2 items-start gap-3">
            <TextRow label={t("workflows.review.max")} value={field("rounds") ?? ""} placeholder="2" onChange={(value) => change({ rounds: numberOr(value) })} />
            <ChoiceRow label={t("workflows.review.stuck")} value={field("on_reject") ?? "ask"}
              choices={["ask", "fail", "continue"].map((value) => ({ value, label: t(`workflows.review.stuck.${value}`) }))}
              onChange={(value) => change({ on_reject: value === "ask" ? undefined : value })} />
          </div>
          <AreaRow label={t("workflows.review.prompt")} rows={3} value={field("prompt") ?? ""} references={refs} onChange={(value) => change({ prompt: value === "" ? undefined : value })} />
        </>
      )}
    </>
  );
}

/** Juntar respostas sem modelo: a operação, as respostas e o que a operação pede. */
function ReduceFields({ step, set, put }: { step: StepDoc; set: Set; put: Put }) {
  const { t } = useTranslation();
  const field = (key: string) => fieldText(step.fields, key) ?? "";
  const op = field("op") || "concat";
  const from = step.fields.from;
  const extra = ({ concat: "separator", pick: "path", template: "template", filter: "where" } as Record<string, string>)[op];
  return (
    <>
      <ChoiceRow label={t("workflows.field.op")} value={op} choices={REDUCE_OPS.map((value) => ({ value, label: t(`workflows.op.${value}`) }))}
        onChange={(value) => set({ op: value, separator: undefined, path: undefined, template: undefined, where: undefined })} />
      {op !== "template" && (
        <AreaRow label={t("workflows.field.from")} rows={3} value={Array.isArray(from) ? from.join("\n") : field("from")} hint={t("workflows.field.fromHint", { example: "{{ steps.passo.output }}" })}
          same={sameLines}
          onChange={(value) => set({ from: value.split("\n").map((line) => line.trim()).filter(Boolean) })} />
      )}
      {extra && <TextRow label={t(`workflows.field.${extra}`)} value={field(extra)} onChange={put(extra)} />}
    </>
  );
}

/** De quem o passo depende. Sem ninguém marcado em passo nenhum, vale a ordem do desenho. */
function Needs({ doc, step, onEdit }: { doc: WorkflowDoc; step: StepDoc; onEdit: (edit: Edit) => void }) {
  const { t } = useTranslation();
  const others = doc.steps.filter((other) => other.index !== step.index && other.id);
  if (others.length === 0) return null;
  const current = needsOf(doc.steps, step.index);
  const toggle = (id: string, on: boolean) =>
    onEdit((source) => setNeeds(source, step.index, on ? [...current, id] : current.filter((need) => need !== id)));
  return (
    <fieldset className="flex flex-col gap-1.5">
      <legend className="mb-1.5 text-sm font-medium">{t("workflows.field.needs")}</legend>
      {others.map((other) => (
        <label key={other.index} className="flex items-center gap-2 text-sm">
          <Checkbox aria-label={t("workflows.field.needsStep", { name: other.label })} checked={current.includes(other.id)} onCheckedChange={(on) => toggle(other.id, on === true)}>
            <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
          </Checkbox>
          <span className="truncate">{other.label}</span>
        </label>
      ))}
      <p className="text-muted-fg text-xs">{t(isGraph(doc.steps) ? "workflows.field.needsHint" : "workflows.field.needsOrder")}</p>
    </fieldset>
  );
}
