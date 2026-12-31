import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { PlusIcon, TrashIcon } from "lucide-react";
import { AGENT_LABEL, isAgentKind, type LabelRule } from "@/api";
import { useLabelRules, useProjects, useSetLabelRules } from "@/lib/daemon";
import { PanelBlock } from "@/components/settings/PanelBlock";

/** Valor do Select para "qualquer" (o Select não aceita string vazia como item). */
const ANY = "*";
const MAX_RULES = 50;

/** Regras de etiqueta automática: ficam no daemon e valem para as tarefas enviadas pelo usuário. */
export function LabelRulesSettings() {
  const { t } = useTranslation();
  const saved = useLabelRules();
  const save = useSetLabelRules();
  const projects = useProjects().data ?? [];
  const [draft, setDraft] = useState<LabelRule[] | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  useEffect(() => {
    // Relendo, o que está no cache pode ser de antes de um import: o rascunho parte do que chegar.
    if (saved.data && !saved.isFetching && !saved.isError && draft === null) setDraft(saved.data);
  }, [saved.data, saved.isFetching, saved.isError, draft]);

  // Sem rascunho, a releitura que falha também conta: salvar as regras de antes apagaria as importadas.
  if (saved.isError && draft === null) return <p role="alert" className="text-failed text-sm">{t("labelRules.loadError")}</p>;
  if (!draft) return null;
  const update = (index: number, patch: Partial<LabelRule>) => {
    setDraft(draft.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)));
    setStatus(null);
  };
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved.data);
  const submit = async () => {
    setStatus(null);
    try {
      const next = await save.mutateAsync(draft);
      setDraft(next);
      setStatus({ kind: "ok", text: t("labelRules.saved") });
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("labelRules.error") });
    }
  };
  const projectItems = [
    { value: ANY, label: t("labelRules.anyProject") },
    ...projects.map((p) => ({ value: p.path, label: p.name })),
  ];
  const agentItems = [
    { value: ANY, label: t("labelRules.anyAgent") },
    ...Object.entries(AGENT_LABEL).map(([value, label]) => ({ value, label })),
  ];

  return (
    <PanelBlock id="label-rules-title" title={t("labelRules.title")} description={t("labelRules.description")}>
      {draft.length === 0 && <p className="text-muted-fg text-sm">{t("labelRules.empty")}</p>}
      <ul className="flex flex-col gap-3">
        {draft.map((rule, index) => {
          const n = index + 1;
          // Projeto que não está mais cadastrado continua aparecendo pela pasta.
          const items = rule.project && !projectItems.some((i) => i.value === rule.project)
            ? [...projectItems, { value: rule.project, label: rule.project }]
            : projectItems;
          return (
            <li key={index} aria-label={t("labelRules.rule", { n })} className="border-line grid gap-2 rounded-md border p-3 sm:grid-cols-2">
              <Field>
                <FieldLabel>{t("labelRules.label")}</FieldLabel>
                <Input value={rule.label} placeholder={t("labelRules.labelPlaceholder")}
                  onChange={(e) => update(index, { label: e.currentTarget.value })} />
              </Field>
              <Field>
                <FieldLabel>{t("labelRules.promptContains")}</FieldLabel>
                <Input value={rule.prompt_contains ?? ""} placeholder={t("labelRules.promptPlaceholder")}
                  onChange={(e) => update(index, { prompt_contains: e.currentTarget.value || null })} />
              </Field>
              <Field>
                <FieldLabel>{t("labelRules.project")}</FieldLabel>
                <Select value={rule.project ?? ANY} items={items}
                  onValueChange={(v) => typeof v === "string" && update(index, { project: v === ANY ? null : v })}>
                  <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    {items.map((i) => <SelectItem key={i.value} value={i.value}>{i.label}</SelectItem>)}
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel>{t("labelRules.agent")}</FieldLabel>
                <Select value={rule.agent ?? ANY} items={agentItems}
                  onValueChange={(v) => update(index, { agent: isAgentKind(v) ? v : null })}>
                  <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    {agentItems.map((i) => <SelectItem key={i.value} value={i.value}>{i.label}</SelectItem>)}
                  </SelectContent>
                </Select>
              </Field>
              <div className="sm:col-span-2">
                <Button aria-label={t("labelRules.remove", { n })} onClick={() => {
                  setDraft(draft.filter((_, i) => i !== index));
                  setStatus(null);
                }}>
                  <TrashIcon aria-hidden="true" /> {t("labelRules.removeShort")}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => {
          setDraft([...draft, { label: "", prompt_contains: null, project: null, agent: null }]);
          setStatus(null);
        }} disabled={draft.length >= MAX_RULES}>
          <PlusIcon aria-hidden="true" /> {t("labelRules.add")}
        </Button>
        <Button onClick={() => void submit()} disabled={save.isPending || !dirty} className="bg-primary text-primary-fg border-primary">
          {t("labelRules.save")}
        </Button>
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={status.kind === "error" ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            {status.text}
          </p>
        )}
      </div>
    </PanelBlock>
  );
}
