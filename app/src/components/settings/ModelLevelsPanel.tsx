// Quem atende cada nível de modelo (ADR 0051). Vale para o que um agent delega por nível.
import { useTranslation } from "react-i18next";
import { AGENT_LABEL, type LevelTarget, type ModelLevel } from "@/api";
import { TurnOptionsButton } from "@/components/ComposerParts";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useAgents } from "@/lib/daemon";
import { MODEL_LEVELS, useModelLevels, useSaveModelLevels } from "@/lib/daemon/model-levels";
import { NO_OPTIONS } from "@/lib/task-chat";

/** Uma linha por nível, com o mesmo seletor de CLI, modelo e esforço do chat. Escolher grava na hora. */
export function ModelLevelsPanel() {
  const { t } = useTranslation();
  const query = useModelLevels();
  const save = useSaveModelLevels();
  const agents = useAgents().data ?? [];
  // Enquanto grava, vale o que foi escolhido: uma segunda escolha não desfaz a primeira.
  const value = save.isPending ? save.variables : query.data;
  const set = (level: ModelLevel, target: LevelTarget) => {
    if (value) save.mutate({ ...value, [level]: target });
  };
  const error = query.error ?? save.error;
  return (
    <SettingsGroup title={t("levels.title")} description={t("levels.description")}>
      {value && MODEL_LEVELS.map((level) => {
        const target = value[level];
        const available = (kind: string) => agents.some((a) => a.kind === kind && a.available);
        return (
          <SettingLine key={level} label={t(`levels.${level}`)} hint={t(`levels.${level}.use`)}
            detail={agents.length > 0 && !available(target.agent) && (
              <p className="text-waiting text-xs">{t("levels.missing", { agent: AGENT_LABEL[target.agent] })}</p>
            )}>
            <TurnOptionsButton agent={target.agent} field={t("levels.field", { level: t(`levels.${level}`) })}
              base={{ autonomy: "full", model: target.model, effort: target.effort }} options={NO_OPTIONS}
              setOptions={(next) => set(level, {
                ...target,
                model: next.model == null ? target.model : next.model || null,
                effort: next.effort == null ? target.effort : next.effort || null,
              })}
              others={agents.filter((a) => a.available && a.kind !== target.agent).map((a) => a.kind)}
              onAgentChange={(agent, next) => set(level, { agent, model: next.model || null, effort: next.effort || null })} />
          </SettingLine>
        );
      })}
      {!value && !error && <p role="status" className="text-muted-fg px-3 py-3 text-xs">{t("levels.loading")}</p>}
      {error && <p role="alert" className="text-failed px-3 py-2 text-xs">{error.message}</p>}
    </SettingsGroup>
  );
}
