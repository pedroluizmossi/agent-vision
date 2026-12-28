import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { TriangleAlertIcon } from "lucide-react";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { useCodeMode, useSetCodeMode } from "@/lib/daemon/code-mode";

/** Liga o Code Mode nas sessões novas do Claude Code. A opção fica no daemon; as conversas abertas seguem no modo delas. */
export function CodeModePanel() {
  const { t } = useTranslation();
  const setting = useCodeMode();
  const save = useSetCodeMode();
  const error = save.error ?? setting.error;
  const blocked = setting.data?.enabled ? setting.data.blocked_by : [];
  return (
    <PanelBlock id="settings-code-mode" title={t("codeMode.title")} description={t("codeMode.description")}>
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      <label className="flex items-center gap-3 text-sm">
        <Switch aria-label={t("codeMode.enable")} checked={setting.data?.enabled ?? false} disabled={!setting.data || save.isPending}
          onCheckedChange={(on) => save.mutate(on)}>
          <SwitchThumb />
        </Switch>
        <span>
          <span className="block font-medium">{t("codeMode.enable")}</span>
          <span className="text-muted-fg block text-xs">{t("codeMode.enableHint")}</span>
        </span>
      </label>
      {blocked.length > 0 && (
        <p role="status" className="text-waiting flex items-start gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <span className="min-w-0 break-words">{t("codeMode.blocked", { files: blocked.join(", ") })}</span>
        </p>
      )}
    </PanelBlock>
  );
}
