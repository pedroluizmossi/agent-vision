import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { useSavePanels, useSystem } from "@/lib/daemon";

/** Liga os painéis montados pelo agent para todo o sistema. A opção fica no daemon e vale para as tarefas novas. */
export function ConversationPanels() {
  const { t } = useTranslation();
  const system = useSystem(true);
  const save = useSavePanels();
  const enabled = system.data?.panels;
  return (
    <PanelBlock id="agent-panels-title" title={t("agentPanels.title")} description={t("agentPanels.description")}>
      {(save.isError || system.isError) && <p role="alert" className="text-failed text-sm">{(save.error ?? system.error)!.message}</p>}
      <label className="flex items-center gap-3 text-sm">
        <Switch aria-label={t("agentPanels.enable")} checked={enabled ?? false} disabled={enabled === undefined || save.isPending}
          onCheckedChange={(on) => save.mutate(on)}>
          <SwitchThumb />
        </Switch>
        <span>
          <span className="block font-medium">{t("agentPanels.enable")}</span>
          <span className="text-muted-fg block text-xs">{t("agentPanels.enableHint")}</span>
        </span>
      </label>
    </PanelBlock>
  );
}
