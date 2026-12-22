// Quem atende cada nível de modelo (ADR 0051). Vale para o que um agent delega por nível.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Button } from "@ui-sdk/react/button";
import { AGENT_LABEL, type AgentKind, type LevelTarget, type ModelLevel, type ModelLevels } from "@/api";
import { ModelFields } from "@/components/ModelFields";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { useAgents } from "@/lib/daemon";
import { MODEL_LEVELS, useModelLevels, useSaveModelLevels } from "@/lib/daemon/model-levels";

export function ModelLevelsPanel() {
  const { t } = useTranslation();
  const query = useModelLevels();
  const save = useSaveModelLevels();
  const agents = useAgents().data ?? [];
  const [draft, setDraft] = useState<ModelLevels | null>(null);
  const value = draft ?? query.data;
  const set = (level: ModelLevel, target: LevelTarget) => {
    if (!value) return;
    setDraft({ ...value, [level]: target });
    save.reset();
  };
  return (
    <PanelBlock id="settings-model-levels" title={t("levels.title")} description={t("levels.description")}>
      {!value ? (
        <p role={query.isError ? "alert" : "status"} className={query.isError ? "text-failed text-sm" : "text-muted-fg text-sm"}>{query.isError ? query.error.message : t("levels.loading")}</p>
      ) : (
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); save.mutate(value, { onSuccess: () => setDraft(null) }); }}>
          {MODEL_LEVELS.map((level) => {
            const target = value[level];
            const installed = agents.find((a) => a.kind === target.agent)?.available ?? false;
            const items = agents.filter((a) => a.available || a.kind === target.agent).map((a) => ({ value: a.kind, label: AGENT_LABEL[a.kind] }));
            return (
              <fieldset key={level} className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-3">
                <legend className="px-1 text-sm font-medium">{t(`levels.${level}`)}</legend>
                <p className="text-muted-fg text-xs">{t(`levels.${level}.use`)}</p>
                <div className="grid min-w-0 gap-3 sm:grid-cols-3">
                  <div className="flex min-w-0 flex-col gap-1.5">
                    <span aria-hidden className="text-sm font-medium">{t("levels.agent")}</span>
                    <Select value={target.agent} items={items} onValueChange={(agent) => { if (agent && agent !== target.agent) set(level, { agent: agent as AgentKind, model: null, effort: null }); }}>
                      <SelectTrigger aria-label={t("levels.agentOf", { level: t(`levels.${level}`) })} className="w-full justify-between"><SelectValue /></SelectTrigger>
                      <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
                    </Select>
                  </div>
                  <ModelFields agent={target.agent} enabled={installed} model={target.model} effort={target.effort}
                    onModelChange={(model) => set(level, { ...target, model, effort: null })} onEffortChange={(effort) => set(level, { ...target, effort })} />
                </div>
                {agents.length > 0 && !installed && <p className="text-waiting text-xs">{t("levels.missing", { agent: AGENT_LABEL[target.agent] })}</p>}
              </fieldset>
            );
          })}
          {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
          <div className="flex justify-end">
            <Button type="submit" className="bg-primary text-primary-fg border-primary" disabled={!draft || save.isPending}>{t("levels.save")}</Button>
          </div>
        </form>
      )}
    </PanelBlock>
  );
}
