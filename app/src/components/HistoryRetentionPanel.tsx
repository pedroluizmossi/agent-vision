import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { ScissorsIcon } from "lucide-react";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useHistoryRetention, useSetHistoryRetention, useShortenHistory } from "@/lib/daemon/history-retention";
import { bytes } from "@/lib/format";

const OFF = "off";
/** Os prazos que o daemon aceita para encurtar sozinho. */
const AUTO_DAYS = [30, 90, 180];
const AGES = [7, 30, 90, 180];

/** Encurta o detalhe das ferramentas nas tarefas antigas: sozinho, depois de um prazo, ou agora, contando antes. */
export function HistoryRetentionPanel() {
  const { t } = useTranslation();
  const setting = useHistoryRetention();
  const save = useSetHistoryRetention();
  const run = useShortenHistory();
  const [age, setAge] = useState("30");
  const report = run.data;
  const days = (count: number) => t("historyRetention.days", { count });
  const auto = [{ value: OFF, label: t("historyRetention.off") }, ...AUTO_DAYS.map((n) => ({ value: String(n), label: t("historyRetention.after", { count: n }) }))];
  const ages = AGES.map((n) => ({ value: String(n), label: days(n) }));
  const autoError = save.error ?? setting.error;
  return (
    <SettingsGroup title={t("historyRetention.title")} description={t("historyRetention.description")}>
      <SettingLine label={t("historyRetention.auto")} hint={t("historyRetention.autoHint")}
        detail={autoError && <p role="alert" className="text-failed text-xs">{autoError.message}</p>}>
        {/* Sem a resposta do daemon, nada selecionado: "Desligado" seria um palpite. */}
        <Select items={auto} value={setting.data ? String(setting.data.days ?? OFF) : null} placeholder="—" disabled={!setting.data || save.isPending}
          onValueChange={(value) => typeof value === "string" && save.mutate(value === OFF ? null : Number(value))}>
          <SelectTrigger aria-label={t("historyRetention.auto")} className="w-44"><SelectValue /></SelectTrigger>
          <SelectContent>{auto.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      </SettingLine>
      <SettingLine label={t("historyRetention.now")} hint={t("historyRetention.nowHint")}
        detail={<>
          <div role="status" className="text-sm">
            {report && (report.tasks === 0
              ? t("historyRetention.nothing", { age: days(report.days) })
              : report.dry_run
                ? t("historyRetention.preview", { age: days(report.days), count: report.tasks, size: bytes(report.bytes) })
                : t("historyRetention.done", { count: report.tasks }))}
            {report && report.freed_bytes > 0 && ` ${t("maintenance.freed", { size: bytes(report.freed_bytes) })}`}
          </div>
          {run.error && <p role="alert" className="text-failed text-xs">{run.error.message || t("historyRetention.error")}</p>}
        </>}>
        <Select items={ages} value={age} disabled={run.isPending} onValueChange={(value) => {
          if (typeof value !== "string") return;
          setAge(value);
          run.reset();
        }}>
          <SelectTrigger aria-label={t("historyRetention.age")} className="w-32"><SelectValue /></SelectTrigger>
          <SelectContent>{ages.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
        <Button onClick={() => run.mutate({ days: Number(age), dryRun: true })} disabled={run.isPending}>{t("historyRetention.count")}</Button>
        {report?.dry_run && report.tasks > 0 && (
          // Encurta o que a contagem acabou de mostrar: um passo deste formulário, não uma ação do catálogo.
          <Button className="text-failed" onClick={() => run.mutate({ days: report.days, dryRun: false })} disabled={run.isPending}
            data-agent-confirm={t("historyRetention.confirm", { count: report.tasks })}>
            <ScissorsIcon aria-hidden /> {t("historyRetention.shorten", { count: report.tasks })}
          </Button>
        )}
      </SettingLine>
    </SettingsGroup>
  );
}
