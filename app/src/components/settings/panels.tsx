import { VaultPanel } from "@/components/settings/VaultPanel";
import { AssistantSettings } from "@/components/AssistantSettings";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { LabelRulesSettings } from "@/components/LabelRulesSettings";
import { HistoryRetentionPanel } from "@/components/HistoryRetentionPanel";
import { MaintenancePanel } from "@/components/MaintenancePanel";
import { BuildCleanupPanel, CloseWhenMergedPanel } from "@/components/WorktreeUpkeepPanels";
import { AgentHelpersPanel } from "@/components/settings/AgentHelpersPanel";
import { AgentPreferencesPanel } from "@/components/settings/AgentPreferencesPanel";
import { ApiTokensPanel } from "@/components/settings/ApiTokensPanel";
import { BenchmarksPanel } from "@/components/settings/BenchmarksPanel";
import { ConversationPanels } from "@/components/settings/ConversationPanels";
import { ConnectionsPanel } from "@/components/settings/ConnectionsPanel";
import { SkillsPanel } from "@/components/settings/SkillsPanel";
import { ModelLevelsPanel } from "@/components/settings/ModelLevelsPanel";
import { AwakePanel } from "@/components/settings/AwakePanel";
import { ResourceLimitsPanel } from "@/components/settings/ResourceLimitsPanel";
import { SubtaskLimitsPanel } from "@/components/settings/SubtaskLimitsPanel";
import { WorktreeIncludePanel } from "@/components/settings/WorktreeIncludePanel";
import { MachinesPanel } from "@/components/settings/MachinesPanel";
import { PluginsPanel } from "@/components/settings/PluginsPanel";
import { ProvidersPanel } from "@/components/settings/ProvidersPanel";
import { SystemPanel } from "@/components/settings/SystemPanel";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { CefRendererPanel } from "@/components/settings/CefRendererPanel";
import { BotsPanel } from "@/components/bots/BotsPanel";
import { DialogClose } from "@ui-sdk/react/dialog";
import { WandSparklesIcon } from "lucide-react";
import { runAction } from "@/lib/actions";

/** O bloco de cada configuração `panel` que não é de um agent (as dele ficam na `AgentPage`); `target` é o campo que a busca pediu dentro dele (`system:<id>`). */
export const SETTINGS_PANELS: Record<string, (props: { target?: string }) => ReactNode> = {
  agentPreferences: () => <AgentPreferencesPanel />,
  labelRules: () => <LabelRulesSettings />,
  modelLevels: () => <ModelLevelsPanel />,
  agentPanels: () => <ConversationPanels />,
  agentHelpers: () => <AgentHelpersPanel />,
  assistantLevel: () => <AssistantSettings />,
  bots: () => <BotsPanel />,
  connections: () => <ConnectionsPanel />,
  vault: () => <VaultPanel />,
  skills: () => <SkillsPanel />,
  integrations: () => <ProvidersPanel />,
  benchmarks: () => <BenchmarksPanel />,
  apiTokens: () => <ApiTokensPanel />,
  plugins: () => <PluginsPanel />,
  machines: () => <MachinesPanel />,
  awake: () => <AwakePanel />,
  resourceLimits: () => <ResourceLimitsPanel />,
  subtaskLimits: () => <SubtaskLimitsPanel />,
  worktreeInclude: () => <WorktreeIncludePanel />,
  maintenance: () => <MaintenancePanel />,
  closeWhenMerged: () => <CloseWhenMergedPanel />,
  buildCleanup: () => <BuildCleanupPanel />,
  historyRetention: () => <HistoryRetentionPanel />,
  system: ({ target }) => <SystemPanel active target={target} />,
  cefRenderer: () => <CefRendererPanel />,
  setupWizard: () => <SetupWizardPanel />,
};

/** Reabre o assistente de configuração: fecha as Configurações e abre o modal dele. */
function SetupWizardPanel() {
  const { t } = useTranslation();
  return (
    <SettingsGroup title={t("setup.settingsTitle")}>
      <SettingLine label={t("setup.settingsTitle")} hint={t("setup.settingsDescription")}>
        <DialogClose onClick={() => runAction("help.setup")}>
          <WandSparklesIcon aria-hidden className="size-4" /> <span>{t("setup.action")}</span>
        </DialogClose>
      </SettingLine>
    </SettingsGroup>
  );
}
