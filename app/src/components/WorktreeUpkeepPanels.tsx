import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Trash2Icon } from "lucide-react";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useBuildCleanup, useCleanBuilds, useCloseWhenMerged, useSetBuildCleanup, useSetCloseWhenMerged } from "@/lib/daemon/worktree-upkeep";
import { bytes } from "@/lib/format";

const OFF = "off";
/** Os prazos que o daemon aceita. */
const DAYS = [1, 3, 7, 30];

/** Encerra a tarefa quando o trabalho dela entra por um pull request mesclado. */
export function CloseWhenMergedPanel() {
  const { t } = useTranslation();
  const setting = useCloseWhenMerged();
  const save = useSetCloseWhenMerged();
  const error = save.error ?? setting.error;
  return (
    <SettingsGroup title={t("closeWhenMerged.title")}>
      <SettingLine inline label={t("closeWhenMerged.enable")} hint={t("closeWhenMerged.description")} help={t("closeWhenMerged.help")}
        detail={error && <p role="alert" className="text-failed text-xs">{error.message}</p>}>
        {/* Sem a resposta do daemon, a chave desligada seria um palpite. */}
        {!setting.data && <span className="text-muted-fg text-sm">—</span>}
        <Switch aria-label={t("closeWhenMerged.enable")} checked={setting.data?.enabled ?? false} disabled={!setting.data || save.isPending}
          onCheckedChange={(on) => save.mutate(on)}>
          <SwitchThumb />
        </Switch>
      </SettingLine>
    </SettingsGroup>
  );
}

/** Apaga o build das worktrees paradas: sozinho, depois de um prazo, ou agora, contando antes. */
export function BuildCleanupPanel() {
  const { t } = useTranslation();
  const setting = useBuildCleanup();
  const save = useSetBuildCleanup();
  const run = useCleanBuilds();
  const [age, setAge] = useState("7");
  const report = run.data;
  const scope = (days: number) => (days === 0 ? t("buildCleanup.all") : t("buildCleanup.idle", { count: days }));
  const auto = [{ value: OFF, label: t("buildCleanup.off") }, ...DAYS.map((n) => ({ value: String(n), label: t("buildCleanup.after", { count: n }) }))];
  const ages = [...DAYS, 0].map((n) => ({ value: String(n), label: scope(n) }));
  const autoError = save.error ?? setting.error;
  return (
    <SettingsGroup title={t("buildCleanup.title")} description={t("buildCleanup.description")}>
      <SettingLine label={t("buildCleanup.auto")} hint={t("buildCleanup.autoHint")}
        detail={autoError && <p role="alert" className="text-failed text-xs">{autoError.message}</p>}>
        <Select items={auto} value={setting.data ? String(setting.data.days ?? OFF) : null} placeholder="—" disabled={!setting.data || save.isPending}
          onValueChange={(value) => typeof value === "string" && save.mutate(value === OFF ? null : Number(value))}>
          <SelectTrigger aria-label={t("buildCleanup.auto")} className="w-44"><SelectValue /></SelectTrigger>
          <SelectContent>{auto.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      </SettingLine>
      <SettingLine label={t("buildCleanup.now")} hint={t("buildCleanup.nowHint")}
        detail={<>
          <div role="status" className="text-sm">
            {report && (report.tasks === 0
              ? t("buildCleanup.nothing", { scope: scope(report.days) })
              : report.dry_run
                ? t("buildCleanup.preview", { scope: scope(report.days), count: report.tasks, size: bytes(report.bytes) })
                : t("buildCleanup.done", { count: report.tasks, size: bytes(report.bytes) }))}
            {report && report.skipped > 0 && ` ${t("buildCleanup.skipped", { count: report.skipped })}`}
          </div>
          {run.error && <p role="alert" className="text-failed text-xs">{run.error.message || t("buildCleanup.error")}</p>}
        </>}>
        <Select items={ages} value={age} disabled={run.isPending} onValueChange={(value) => {
          if (typeof value !== "string") return;
          setAge(value);
          run.reset();
        }}>
          <SelectTrigger aria-label={t("buildCleanup.scope")} className="w-52"><SelectValue /></SelectTrigger>
          <SelectContent>{ages.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
        <Button onClick={() => run.mutate({ days: Number(age), dryRun: true })} disabled={run.isPending}>{t("buildCleanup.count")}</Button>
        {report?.dry_run && report.tasks > 0 && (
          // Apaga o que a contagem acabou de mostrar: um passo deste formulário, não uma ação do catálogo.
          <Button className="text-failed" onClick={() => run.mutate({ days: report.days, dryRun: false })} disabled={run.isPending}
            data-agent-confirm={t("buildCleanup.confirm", { count: report.tasks })}>
            <Trash2Icon aria-hidden /> {t("buildCleanup.delete", { count: report.tasks })}
          </Button>
        )}
      </SettingLine>
    </SettingsGroup>
  );
}
