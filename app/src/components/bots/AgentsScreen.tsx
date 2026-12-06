import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { BotMessageSquareIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import type { Preset } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { PresetEditor } from "@/components/PresetsDialog";
import { BotsArea } from "@/components/bots/BotsArea";
import { botsUsingAgent } from "@/lib/agents";
import { runCommand } from "@/lib/commands";
import { useBots } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { validateRootSearch } from "@/router-search";

/**
 * `#/agents`: o cadastro dos agents (presets) como tela da área de bots, no lugar do antigo diálogo do cabeçalho. O
 * agent aberto fica na URL (`?preset=<id>`, e não `agent`, que é o filtro de CLI da tabela de tarefas), e cada um mostra os bots que o usam, com o atalho para criar outro.
 */
export function AgentsScreen({ agentId, onSelect }: { agentId?: string; onSelect: (id: string | null) => void }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  // A URL escolhe o agent ao abrir a tela; depois ela só acompanha o que o usuário abre (o "Novo" fica na lista).
  const [initial] = useState(agentId ?? null);
  return (
    <BotsArea title={t("agents.screen.title")} subtitle={t("agents.screen.subtitle")}>
      <div className="border-line flex h-[min(53rem,calc(100dvh-12rem))] min-h-[32rem] shrink-0 rounded-lg border p-4">
        <PresetEditor
          active
          defaults={settings}
          initialId={initial}
          onSelect={onSelect}
          aside={(preset) => <AgentBots preset={preset} />}
        />
      </div>
    </BotsArea>
  );
}

/** "Bots com este agent": quem usa o agent e em que papel, com o atalho para um bot novo já com ele. */
function AgentBots({ preset }: { preset: Preset }) {
  const { t } = useTranslation();
  const bots = useBots();
  const using = botsUsingAgent(bots.data ?? [], preset.id);
  return (
    <FieldSet>
      <FieldLegend>{t("agents.bots.title")}</FieldLegend>
      <FieldDescription>{t("agents.bots.hint")}</FieldDescription>
      {bots.isSuccess && using.length === 0 && <p className="text-muted-fg text-sm">{t("agents.bots.none")}</p>}
      {using.length > 0 && (
        <ul aria-label={t("agents.bots.title")} className="flex flex-wrap gap-2">
          {using.map(({ bot, roles }) => (
            <li key={bot.id}>
              <Link
                to="/bots/$botId"
                params={{ botId: bot.id }}
                search={(s) => validateRootSearch(s)}
                className="border-line hover:bg-muted flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-sm no-underline"
              >
                <EntityAvatar avatar={bot.avatar} name={bot.name} size="xs" />
                <span className="font-medium">{bot.name}</span>
                <span className="text-muted-fg text-xs">{roles.map((role) => t(`agents.bots.role.${role}`)).join(" · ")}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
      <Button className="w-fit" onClick={() => runCommand("bot-wizard", { presetId: preset.id })}>
        <BotMessageSquareIcon aria-hidden /> {t("agents.bots.create")}
      </Button>
    </FieldSet>
  );
}
