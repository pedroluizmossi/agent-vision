import { VaultPanel } from "@/components/settings/VaultPanel";
import { AssistantSettings } from "@/components/AssistantSettings";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BlockedModelsSettings } from "@/components/BlockedModelsSettings";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { LabelRulesSettings } from "@/components/LabelRulesSettings";
import { MaintenancePanel } from "@/components/MaintenancePanel";
import { WebhookSettings } from "@/components/WebhookSettings";
import { ApiTokensPanel } from "@/components/settings/ApiTokensPanel";
import { BenchmarksPanel } from "@/components/settings/BenchmarksPanel";
import { CodeModePanel } from "@/components/settings/CodeModePanel";
import { CompactionPanel } from "@/components/settings/CompactionPanel";
import { ConversationPanels } from "@/components/settings/ConversationPanels";
import { ConnectionsPanel } from "@/components/settings/ConnectionsPanel";
import { SkillsPanel } from "@/components/settings/SkillsPanel";
import { ModelLevelsPanel } from "@/components/settings/ModelLevelsPanel";
import { ResourceLimitsPanel } from "@/components/settings/ResourceLimitsPanel";
import { PluginsPanel } from "@/components/settings/PluginsPanel";
import { ProvidersPanel } from "@/components/settings/ProvidersPanel";
import { SystemPanel } from "@/components/settings/SystemPanel";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { CefRendererPanel } from "@/components/settings/CefRendererPanel";
import { BotsPanel } from "@/components/bots/BotsPanel";
import { DialogClose } from "@ui-sdk/react/dialog";
import { WandSparklesIcon } from "lucide-react";
import { runAction } from "@/lib/actions";

/** O bloco de cada configuração `panel`; `target` é o campo que a busca pediu dentro dele (`system:<id>`). */
export const SETTINGS_PANELS: Record<string, (props: { target?: string }) => ReactNode> = {
  webhook: () => <WebhookSettings />,
  labelRules: () => <LabelRulesSettings />,
  modelLevels: () => <ModelLevelsPanel />,
  agentPanels: () => <ConversationPanels />,
  compaction: () => <CompactionPanel />,
  codeMode: () => <CodeModePanel />,
  blockedModels: () => <BlockedModelsSettings />,
  assistantLevel: () => <AssistantSettings />,
  claudeAccounts: () => <ClaudeAccountsSettings />,
  bots: () => <BotsPanel />,
  connections: () => <ConnectionsPanel />,
  vault: () => <VaultPanel />,
  skills: () => <SkillsPanel />,
  integrations: () => <ProvidersPanel />,
  benchmarks: () => <BenchmarksPanel />,
  apiTokens: () => <ApiTokensPanel />,
  plugins: () => <PluginsPanel />,
  resourceLimits: () => <ResourceLimitsPanel />,
  maintenance: () => <MaintenancePanel />,
  system: ({ target }) => <SystemPanel active target={target} />,
  cefRenderer: () => <CefRendererPanel />,
  setupWizard: () => <SetupWizardPanel />,
};

/** Reabre o assistente de configuração: fecha as Configurações e abre o modal dele. */
function SetupWizardPanel() {
  const { t } = useTranslation();
  return (
    <PanelBlock id="settings-setup-wizard" title={t("setup.settingsTitle")} description={t("setup.settingsDescription")}>
      <DialogClose onClick={() => runAction("help.setup")} className="self-start">
        <WandSparklesIcon aria-hidden className="size-4" /> <span>{t("setup.action")}</span>
      </DialogClose>
    </PanelBlock>
  );
}
