import { useTranslation } from "react-i18next";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, type CompactionSetting, type InheritedLimit } from "@/api";
import { AgentFace } from "@/components/TaskFace";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { compactionOptions, inheritedKey, replacesModels } from "@/lib/compaction";
import { useCompaction, useSetCompaction } from "@/lib/daemon/compaction";
import { compactCount, count } from "@/lib/format";

const INHERIT = "inherit";

/** Quando cada CLI compacta a conversa. O único lugar que muda isso; sem escolha, vale a configuração da CLI. Grava na hora. */
export function CompactionPanel() {
  const { t } = useTranslation();
  const settings = useCompaction();
  const save = useSetCompaction();
  return (
    <PanelBlock id="settings-compaction" title={t("compaction.title")} description={t("compaction.description")}>
      {!settings.data ? (
        <p role={settings.isError ? "alert" : "status"} className={settings.isError ? "text-failed text-sm" : "text-muted-fg text-sm"}>
          {settings.isError ? settings.error.message : t("compaction.loading")}
        </p>
      ) : (
        <ul className="divide-line flex flex-col divide-y">
          {settings.data.map((setting) => (
            <CompactionRow key={setting.agent} setting={setting} busy={save.isPending}
              onChange={(tokens) => save.mutate({ agent: setting.agent, tokens })} />
          ))}
        </ul>
      )}
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
    </PanelBlock>
  );
}

function CompactionRow({ setting, busy, onChange }: { setting: CompactionSetting; busy: boolean; onChange: (tokens: number | null) => void }) {
  const { t } = useTranslation();
  const agent = AGENT_LABEL[setting.agent];
  // Com uma conta só, o nome dela não diz nada.
  const accounts = new Set(setting.inherited.map((l) => l.account)).size > 1;
  const items = [
    { value: INHERIT, label: t("compaction.inherit") },
    ...compactionOptions(setting).map((n) => ({ value: String(n), label: t("compaction.tokens", { value: compactCount(n) }) })),
  ];
  return (
    <li className="flex flex-col gap-1.5 py-3 first:pt-0 last:pb-0">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <span className="flex min-w-0 items-center gap-2 text-sm font-medium"><AgentFace agent={setting.agent} size="xs" /> {agent}</span>
        <Select value={setting.tokens == null ? INHERIT : String(setting.tokens)} items={items} disabled={busy}
          onValueChange={(next) => typeof next === "string" && onChange(next === INHERIT ? null : Number(next))}>
          <SelectTrigger aria-label={t("compaction.labelOf", { agent })} className="w-44 justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      {setting.tokens != null ? (
        <p className="text-muted-fg text-xs">{t(replacesModels(setting) ? "compaction.replacesModels" : "compaction.replaces", { agent })}</p>
      ) : setting.inherited.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("compaction.cliDefault", { agent })}</p>
      ) : (
        <ul aria-label={t("compaction.inUseOf", { agent })} className="text-muted-fg flex flex-col gap-0.5 text-xs">
          {setting.inherited.map((limit) => <Inherited key={inheritedKey(limit)} limit={limit} account={accounts} />)}
        </ul>
      )}
    </li>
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
