import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { AgentHelpers } from "@/api";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useAgentHelpers, useSaveAgentHelpers } from "@/lib/daemon/agent-helpers";

const HELPERS = ["turn_notes", "suggest_tasks", "wrap_up", "resume_on_limit"] as const satisfies readonly (keyof AgentHelpers)[];

/** O que o agent-vision faz pelo agent durante a conversa. As opções ficam no daemon e valem ao mudar a chave. */
export function AgentHelpersPanel() {
  const { t } = useTranslation();
  const helpers = useAgentHelpers();
  const save = useSaveAgentHelpers();
  const error = save.error ?? helpers.error;
  return (
    <SettingsGroup title={t("agentHelpers.title")} description={t("agentHelpers.description")}>
      {HELPERS.map((helper) => (
        <SettingLine key={helper} inline label={t(`agentHelpers.${helper}`)} hint={t(`agentHelpers.${helper}.hint`)}>
          <Switch aria-label={t(`agentHelpers.${helper}`)} checked={helpers.data?.[helper] ?? false} disabled={!helpers.data || save.isPending}
            onCheckedChange={(on) => save.mutate({ [helper]: on })}>
            <SwitchThumb />
          </Switch>
        </SettingLine>
      ))}
      {error && <p role="alert" className="text-failed text-xs">{error.message}</p>}
    </SettingsGroup>
  );
}
