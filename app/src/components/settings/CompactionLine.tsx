import { useTranslation } from "react-i18next";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, type AgentKind, type InheritedLimit } from "@/api";
import { SettingLine } from "@/components/settings/SettingsGroup";
import { compactionOptions, inheritedKey, replacesModels } from "@/lib/compaction";
import { useCompaction, useSetCompaction } from "@/lib/daemon/compaction";
import { compactCount, count } from "@/lib/format";

const INHERIT = "inherit";

/** Quando a CLI compacta a conversa. O único lugar que muda isso; sem escolha, vale a configuração da CLI. Grava na hora. */
export function CompactionLine({ agent }: { agent: AgentKind }) {
  const { t } = useTranslation();
  const settings = useCompaction();
  const save = useSetCompaction();
  const setting = settings.data?.find((item) => item.agent === agent);
  const name = AGENT_LABEL[agent];
  const error = settings.error ?? save.error;
  if (settings.data && !setting) return null;
  const detail = !setting || setting.tokens != null || setting.inherited.length > 0 || !!error;
  // Com uma conta só, o nome dela não diz nada.
  const accounts = new Set(setting?.inherited.map((l) => l.account)).size > 1;
  const items = setting ? [
    { value: INHERIT, label: t("compaction.inherit") },
    ...compactionOptions(setting).map((n) => ({ value: String(n), label: t("compaction.tokens", { value: compactCount(n) }) })),
  ] : [];
  return (
    <SettingLine id="compaction" label={t("compaction.title")} hint={t("compaction.description")} help={t("compaction.help")}
      detail={detail && <>
        {!setting && !error && <p role="status" className="text-muted-fg text-xs">{t("compaction.loading")}</p>}
        {setting && (setting.tokens != null ? (
          <p className="text-muted-fg text-xs">{t(replacesModels(setting) ? "compaction.replacesModels" : "compaction.replaces", { agent: name })}</p>
        ) : setting.inherited.length > 0 && (
          <ul aria-label={t("compaction.inUseOf", { agent: name })} className="text-muted-fg flex flex-col gap-0.5 text-xs">
            {setting.inherited.map((limit) => <Inherited key={inheritedKey(limit)} limit={limit} account={accounts} />)}
          </ul>
        ))}
        {error && <p role="alert" className="text-failed text-xs">{error.message}</p>}
      </>}>
      {setting && (
        <Select value={setting.tokens == null ? INHERIT : String(setting.tokens)} items={items} disabled={save.isPending}
          onValueChange={(next) => typeof next === "string" && save.mutate({ agent, tokens: next === INHERIT ? null : Number(next) })}>
          <SelectTrigger aria-label={t("compaction.labelOf", { agent: name })} className="w-64 max-w-full justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      )}
    </SettingLine>
  );
}

function Inherited({ limit, account }: { limit: InheritedLimit; account: boolean }) {
  const { t } = useTranslation();
  const value = limit.tokens != null ? t("compaction.tokens", { value: compactCount(limit.tokens) }) : t("compaction.percent", { value: count(limit.percent ?? 0) });
  return (
    <li className="flex min-w-0 flex-wrap gap-x-1.5" title={limit.source}>
      <span className="text-fg tabular-nums">{value}</span>
      <span className="min-w-0 break-words">{[limit.model ?? t("compaction.allModels"), account && limit.account].filter(Boolean).join(" · ")}</span>
    </li>
  );
}
