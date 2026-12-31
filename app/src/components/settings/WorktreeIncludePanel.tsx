import { useTranslation } from "react-i18next";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useSetWorktreeInclude, useWorktreeInclude } from "@/lib/daemon/worktree-include";

/** Leva os arquivos do `.worktreeinclude` para as worktrees novas. A opção fica no daemon. */
export function WorktreeIncludePanel() {
  const { t } = useTranslation();
  const setting = useWorktreeInclude();
  const save = useSetWorktreeInclude();
  const error = save.error ?? setting.error;
  return (
    <SettingsGroup title={t("worktreeInclude.title")}>
      <SettingLine inline label={t("worktreeInclude.enable")} hint={t("worktreeInclude.description")} help={t("worktreeInclude.help")}
        detail={error && <p role="alert" className="text-failed text-xs">{error.message}</p>}>
        <Switch aria-label={t("worktreeInclude.enable")} checked={setting.data?.enabled ?? false} disabled={!setting.data || save.isPending}
          onCheckedChange={(on) => save.mutate(on)}>
          <SwitchThumb />
        </Switch>
      </SettingLine>
    </SettingsGroup>
  );
}
