import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { CheckIcon, ChevronRightIcon, XIcon } from "lucide-react";
import { AGENT_LABEL, type AgentKind, type BlockedModels } from "@/api";
import { useAgents, useBlockedModels, useModels, useSetBlockedModels } from "@/lib/daemon";
import { groupByProvider } from "@/lib/model-groups";
import { SettingLine } from "@/components/settings/SettingsGroup";

/**
 * Os modelos bloqueados de um agent: ficam no daemon, que recusa tarefa nova com um deles venha de onde vier (app,
 * `av`, MCP, bots). Marcar grava na hora.
 */
export function BlockedModelsLine({ agent }: { agent: AgentKind }) {
  const { t } = useTranslation();
  const blocked = useBlockedModels();
  const available = useAgents().data?.find((a) => a.kind === agent)?.available ?? false;
  const save = useSetBlockedModels();
  const [open, setOpen] = useState(false);
  // O catálogo abre a CLI: só com a lista aberta.
  const models = useModels(agent, open && available);
  const catalog = models.data ?? [];
  const ids = blocked.data?.models[agent] ?? [];
  // Um id bloqueado que a CLI não lista mais continua aqui, para poder desbloquear.
  const missing = ids.filter((id) => !catalog.some((m) => m.id === id));
  const summary = ids.length ? t("blockedModels.count", { count: ids.length }) : t("blockedModels.none");
  const busy = !blocked.data || save.isPending;
  const error = blocked.error ?? save.error;
  const change = (next: string[]) => {
    if (!blocked.data) return;
    const all: BlockedModels["models"] = { ...blocked.data.models };
    if (next.length) all[agent] = next;
    else delete all[agent];
    save.mutate({ models: all });
  };
  const toggle = (id: string, block: boolean) => change(block ? [...ids, id] : ids.filter((x) => x !== id));
  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <SettingLine id="blockedModels" label={t("blockedModels.title")} hint={t("blockedModels.description")} help={t("blockedModels.help")}
        detail={(ids.length > 0 || error) && <>
          {ids.length > 0 && (
            <div className="flex flex-wrap items-center gap-1">
              {ids.map((id) => (
                <Button key={id} disabled={busy} className="bg-muted h-auto max-w-full gap-1 px-2 py-1 text-xs"
                  aria-label={t("settings.unblock", { model: id })} onClick={() => toggle(id, false)}>
                  <span className="truncate">{id}</span><XIcon aria-hidden className="size-3" />
                </Button>
              ))}
              {ids.length > 1 && (
                <Button onClick={() => change([])} disabled={busy}
                  className="text-muted-fg h-auto border-transparent bg-transparent px-2 py-1 text-xs shadow-none">{t("blockedModels.unblockAll")}</Button>
              )}
            </div>
          )}
          {error && <p role="alert" className="text-failed text-xs">{error.message}</p>}
        </>}>
        <CollapsibleTrigger aria-label={t("blockedModels.choose", { agent: AGENT_LABEL[agent], value: summary })} className="group border-input w-64 max-w-full justify-between gap-2 border px-2.5 font-normal">
          {summary}
          <ChevronRightIcon aria-hidden className="size-4 group-aria-expanded:rotate-90" />
        </CollapsibleTrigger>
      </SettingLine>
      <CollapsiblePanel>
        <div className="flex flex-col gap-2 px-3 pb-3">
          {!available ? (
            <p className="text-muted-fg text-xs">{t("blockedModels.unavailable")}</p>
          ) : models.isError ? (
            <p role="alert" className="text-failed text-sm">{models.error.message}</p>
          ) : models.isPending ? (
            <p role="status" className="av-shimmer text-muted-fg text-sm">{t("delegate.loadingModels")}</p>
          ) : (
            <>
              {groupByProvider(catalog).map((group) => (
                <fieldset key={group.provider ?? ""} className="flex flex-col gap-1.5">
                  {group.provider && <legend className="text-muted-fg mb-1 text-xs font-semibold">{group.provider}</legend>}
                  {group.models.map((m) => (
                    <ModelCheck key={m.id} label={m.name} detail={m.name === m.id ? null : m.id} checked={ids.includes(m.id)}
                      disabled={busy} onChange={(block) => toggle(m.id, block)} />
                  ))}
                </fieldset>
              ))}
              {missing.map((id) => (
                <ModelCheck key={id} label={id} detail={t("blockedModels.missing")} checked disabled={busy}
                  onChange={(block) => toggle(id, block)} />
              ))}
            </>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ModelCheck({ label, detail, checked, disabled, onChange }: {
  label: string; detail: string | null; checked: boolean; disabled: boolean; onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-sm">
      <Checkbox aria-label={label} checked={checked} disabled={disabled} onCheckedChange={(value) => onChange(value === true)}>
        <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
      </Checkbox>
      <span className={checked ? "text-muted-fg line-through" : undefined}>{label}</span>
      {detail && <span className="text-muted-fg text-xs">{detail}</span>}
    </label>
  );
}
