import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useAwake, useSaveAwake } from "@/lib/daemon/awake";

/** Não deixar o computador dormir com um agent trabalhando. A escolha fica no daemon e vale ao mudar a chave. */
export function AwakePanel() {
  const { t } = useTranslation();
  const awake = useAwake();
  const save = useSaveAwake();
  const status = awake.data;
  const settings = save.isPending ? save.variables : status?.settings;
  const error = save.error ?? awake.error;
  return (
    <SettingsGroup title={t("awake.title")} description={t("awake.description")}>
      <SettingLine inline label={t("awake.enabled")} hint={t("awake.enabledHint")}
        detail={<>
          {error && <p role="alert" className="text-failed text-xs">{error.message}</p>}
          {status && (
            <p role="status" className={status.state === "unavailable" ? "text-waiting text-xs" : "text-muted-fg text-xs"}>
              {t(`awake.state.${status.state}`)}{status.reason && ` (${status.reason})`}
            </p>
          )}
        </>}>
        <Switch aria-label={t("awake.enabled")} checked={settings?.enabled ?? false} disabled={!settings || save.isPending}
          onCheckedChange={(enabled) => settings && save.mutate({ ...settings, enabled })}>
          <SwitchThumb />
        </Switch>
      </SettingLine>
      {settings?.enabled && (
        <SettingLine inline label={t("awake.onBattery")} hint={t("awake.onBatteryHint")}>
          <Switch aria-label={t("awake.onBattery")} checked={settings.on_battery} disabled={save.isPending}
            onCheckedChange={(on_battery) => save.mutate({ ...settings, on_battery })}>
            <SwitchThumb />
          </Switch>
        </SettingLine>
      )}
    </SettingsGroup>
  );
}
