import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useSavePanels, useSystem } from "@/lib/daemon";

/** Liga os painéis montados pelo agent para todo o sistema. A opção fica no daemon e vale para as tarefas novas. */
export function ConversationPanels() {
  const { t } = useTranslation();
  const system = useSystem(true);
  const save = useSavePanels();
  const enabled = system.data?.panels;
  return (
    <SettingsGroup title={t("agentPanels.title")} description={t("agentPanels.description")}>
      <SettingLine
        inline
        label={t("agentPanels.enable")}
        hint={t("agentPanels.enableHint")}
        detail={(save.isError || system.isError) && (
          <p role="alert" className="text-failed text-xs">{(save.error ?? system.error)!.message}</p>
        )}
      >
        <Switch aria-label={t("agentPanels.enable")} checked={enabled ?? false} disabled={enabled === undefined || save.isPending}
          onCheckedChange={(on) => save.mutate(on)}>
          <SwitchThumb />
        </Switch>
      </SettingLine>
    </SettingsGroup>
  );
}
