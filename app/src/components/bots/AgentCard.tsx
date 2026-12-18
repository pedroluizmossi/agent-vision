import { useNativeIntegrations } from "@/lib/plugins";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import type { Preset } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { AgentChip } from "@/components/StatusBadge";
import { ANY_COMMAND } from "@/components/PresetCommands";
import { validateRootSearch } from "@/router-search";

const PILL = "border-line text-muted-fg rounded-pill border px-2 text-xs whitespace-nowrap";

/**
 * O agent (preset) de um bot em poucas linhas: rosto e nome (que levam à tela Agents), CLI, modelo, autonomia,
 * comandos e ferramentas. Sem preset, o bot roda com o agent padrão do app.
 */
export function AgentCard({ preset, actions }: { preset: Preset | undefined; actions?: ReactNode }) {
  const { t } = useTranslation();
  const native = useNativeIntegrations();
  if (!preset) {
    return (
      <div className="border-line flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3">
        <span className="text-muted-fg text-sm">{t("bots.overview.agentNone")}</span>
        {actions}
      </div>
    );
  }
  const commands = preset.commands ?? [];
  const commandText = commands.includes(ANY_COMMAND)
    ? t("bots.agent.commandsAny")
    : commands.length > 0 ? t("bots.agent.commands", { list: commands.join(", ") }) : t("bots.agent.noCommands");
  return (
    <div className="border-line flex flex-col gap-2 rounded-lg border p-3" aria-label={preset.name}>
      <div className="flex flex-wrap items-center gap-2">
        <EntityAvatar avatar={preset.avatar} name={preset.name} size="sm" />
        <Link
          to="/agents"
          search={(s) => ({ ...validateRootSearch(s), preset: preset.id })}
          className="text-sm font-medium"
        >
          {preset.name}
        </Link>
        <AgentChip agent={preset.agent} />
        {actions && <span className="ms-auto flex flex-wrap gap-1">{actions}</span>}
      </div>
      <div className="flex flex-wrap gap-1">
        <span className={PILL}>{preset.model ?? t("bots.agent.defaultModel")}</span>
        <span className={PILL}>{t(`delegate.autonomy.${preset.autonomy}`)}</span>
        <span className={PILL}>{commandText}</span>
        {preset.plugin_tools?.map((id) => <span key={id} className={PILL}>{id}</span>)}
        {(native && preset.code_index) && <span className={PILL}>{t("bots.agent.codeIndex")}</span>}
        {native && preset.ai_memory && <span className={PILL}>{t("bots.agent.aiMemory")}</span>}
      </div>
    </div>
  );
}
