import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { CheckIcon, ChevronDownIcon, XIcon } from "lucide-react";
import { AGENT_LABEL, type AgentKind, type BlockedModels } from "@/api";
import { useAgents, useBlockedModels, useModels, useSetBlockedModels } from "@/lib/daemon";
import { groupByProvider } from "@/lib/model-groups";
import { PanelBlock } from "@/components/settings/PanelBlock";

/**
 * Modelos bloqueados: ficam no daemon, que recusa tarefa nova com um deles venha de onde vier (app, `av`, MCP,
 * bots). Marcar grava na hora.
 */
export function BlockedModelsSettings() {
  const { t } = useTranslation();
  const blocked = useBlockedModels();
  const agents = useAgents().data ?? [];
  const save = useSetBlockedModels();
  if (blocked.isError) return <p role="alert" className="text-failed text-sm">{blocked.error.message}</p>;
  if (!blocked.data) return null;
  const current = blocked.data;
  const change = (agent: AgentKind, ids: string[]) => {
    const models: BlockedModels["models"] = { ...current.models };
    if (ids.length) models[agent] = ids;
    else delete models[agent];
    save.mutate({ models });
  };
  return (
    <PanelBlock id="blocked-models-title" title={t("blockedModels.title")} description={t("blockedModels.description")}>
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
      <ul className="divide-line flex flex-col divide-y">
        {(Object.keys(AGENT_LABEL) as AgentKind[]).map((agent) => (
          <li key={agent}>
            <AgentBlocked
              agent={agent}
              available={agents.find((a) => a.kind === agent)?.available ?? false}
              ids={current.models[agent] ?? []}
              busy={save.isPending}
              onChange={(ids) => change(agent, ids)}
            />
          </li>
        ))}
      </ul>
    </PanelBlock>
  );
}

function AgentBlocked({ agent, available, ids, busy, onChange }: {
  agent: AgentKind; available: boolean; ids: string[]; busy: boolean; onChange: (ids: string[]) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // O catálogo abre a CLI: só com o bloco aberto.
  const models = useModels(agent, open && available);
  const catalog = models.data ?? [];
  // Um id bloqueado que a CLI não lista mais continua aqui, para poder desbloquear.
  const missing = ids.filter((id) => !catalog.some((m) => m.id === id));
  const toggle = (id: string, block: boolean) => onChange(block ? [...ids, id] : ids.filter((x) => x !== id));
  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <div className="flex items-center gap-2 py-2">
        <CollapsibleTrigger className="flex flex-1 items-center gap-2 text-left text-sm font-medium">
          <ChevronDownIcon aria-hidden className="size-4" />
          {AGENT_LABEL[agent]}
          <span className="text-muted-fg text-xs font-normal">
            {ids.length ? t("blockedModels.count", { count: ids.length }) : t("blockedModels.none")}
          </span>
        </CollapsibleTrigger>
        {ids.length > 0 && (
          <Button onClick={() => onChange([])} disabled={busy}>{t("blockedModels.unblockAll")}</Button>
        )}
      </div>
      {ids.length > 0 && (
        <div className="flex flex-wrap gap-1 pb-2">
          {ids.map((id) => (
            <Button key={id} disabled={busy} className="bg-muted h-auto max-w-full gap-1 px-2 py-1 text-xs"
              aria-label={t("settings.unblock", { model: id })} onClick={() => toggle(id, false)}>
              <span className="truncate">{id}</span><XIcon aria-hidden className="size-3" />
            </Button>
          ))}
        </div>
      )}
      <CollapsiblePanel>
        <div className="flex flex-col gap-2 pb-3 pl-6">
          {!available ? (
            <p className="text-muted-fg text-sm">{t("blockedModels.unavailable")}</p>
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
