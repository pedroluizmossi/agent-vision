import { VaultPanel } from "@/components/settings/VaultPanel";
import { AssistantSettings } from "@/components/AssistantSettings";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { IntegrationSettings } from "@/api";
import { BlockedModelsSettings } from "@/components/BlockedModelsSettings";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { CodeIndexSettings } from "@/components/CodeIndexSettings";
import { IntegrationsSettings } from "@/components/IntegrationsSettings";
import { LabelRulesSettings } from "@/components/LabelRulesSettings";
import { MaintenancePanel } from "@/components/MaintenancePanel";
import { WebhookSettings } from "@/components/WebhookSettings";
import { ApiTokensPanel } from "@/components/settings/ApiTokensPanel";
import { BenchmarksPanel } from "@/components/settings/BenchmarksPanel";
import { ConversationPanels } from "@/components/settings/ConversationPanels";
import { ConnectionsPanel } from "@/components/settings/ConnectionsPanel";
import { SkillsPanel } from "@/components/settings/SkillsPanel";
import { ModelLevelsPanel } from "@/components/settings/ModelLevelsPanel";
import { ResourceLimitsPanel } from "@/components/settings/ResourceLimitsPanel";
import { PluginsPanel } from "@/components/settings/PluginsPanel";
import { SystemPanel } from "@/components/settings/SystemPanel";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { BotsPanel } from "@/components/bots/BotsPanel";
import { DialogClose } from "@ui-sdk/react/dialog";
import { WandSparklesIcon } from "lucide-react";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useIntegrationSettings, useSaveIntegrationSettings } from "@/lib/daemon";

// As integrações ficam no daemon e podem ser recusadas por ele: rascunho com Salvar próprio, ao contrário
// das preferências do app, que valem na hora.
function IntegrationsPanel() {
  const { t } = useTranslation();
  const integrations = useIntegrationSettings(true);
  const save = useSaveIntegrationSettings();
  const [draft, setDraft] = useState<IntegrationSettings | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const saved = integrations.data?.settings;
  const value = draft ?? saved;
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(saved);

  if (!value) {
    return (
      <p role="status" className={cx("text-sm", integrations.isError ? "text-failed" : "text-muted-fg")}>
        {integrations.isError ? integrations.error.message : t("integrations.loading")}
      </p>
    );
  }

  const submit = async () => {
    if (!draft) return;
    setStatus(null);
    try {
      await save.mutateAsync(draft);
      setDraft(null);
      setStatus({ kind: "ok", text: t("integrations.saved") });
    } catch (e) {
      const detail = e instanceof Error ? e.message : "";
      setStatus({
        kind: "error",
        text: detail
          ? t("projects.errorWithDetail", { message: t("integrations.saveError"), detail })
          : t("integrations.saveError"),
      });
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <IntegrationsSettings
        value={value}
        clis={integrations.data?.clis ?? []}
        onChange={(next) => {
          setDraft(next);
          setStatus(null);
        }}
      />
      <div className="flex flex-wrap items-center justify-end gap-2">
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={cx("text-sm", status.kind === "error" ? "text-failed" : "text-muted-fg")}>
            {status.text}
          </p>
        )}
        <Button onClick={() => void submit()} disabled={!dirty || save.isPending} className="bg-primary text-primary-fg border-primary">
          {t("integrations.save")}
        </Button>
      </div>
    </div>
  );
}

/** O bloco de cada configuração `panel`; `target` é o campo que a busca pediu dentro dele (`system:<id>`). */
export const SETTINGS_PANELS: Record<string, (props: { target?: string }) => ReactNode> = {
  webhook: () => <WebhookSettings />,
  labelRules: () => <LabelRulesSettings />,
  modelLevels: () => <ModelLevelsPanel />,
  agentPanels: () => <ConversationPanels />,
  blockedModels: () => <BlockedModelsSettings />,
  assistantLevel: () => <AssistantSettings />,
  claudeAccounts: () => <ClaudeAccountsSettings />,
  bots: () => <BotsPanel />,
  connections: () => <ConnectionsPanel />,
  vault: () => <VaultPanel />,
  skills: () => <SkillsPanel />,
  integrations: () => <IntegrationsPanel />,
  codeIndex: () => <CodeIndexSettings />,
  benchmarks: () => <BenchmarksPanel />,
  apiTokens: () => <ApiTokensPanel />,
  plugins: () => <PluginsPanel />,
  resourceLimits: () => <ResourceLimitsPanel />,
  maintenance: () => <MaintenancePanel />,
  system: ({ target }) => <SystemPanel active target={target} />,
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
