import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { useAgents } from "@/lib/daemon";

/** O mesmo pedido também para outras CLIs, cada uma na sua worktree. */
export function CompareAgents({ agent, alsoTo, onCompareChange, canIsolate, hasRepo, comparing }: {
  agent: AgentKind;
  alsoTo: AgentKind[];
  onCompareChange: (agent: AgentKind, on: boolean) => void;
  canIsolate: boolean;
  hasRepo: boolean;
  comparing: boolean;
}) {
  const { t } = useTranslation();
  const { data: agents = [] } = useAgents();
  const others = agents.filter((a) => a.available && a.kind !== agent);
  if (others.length === 0) return null;
  return (
    <fieldset className="flex flex-col gap-1.5">
      <legend className="mb-1.5 text-sm font-medium">{t("delegate.compareWith")}</legend>
      <span className="flex flex-wrap gap-x-4 gap-y-2">
        {others.map((a) => (
          <label key={a.kind} data-slot="label" className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={alsoTo.includes(a.kind)}
              disabled={!canIsolate || !hasRepo}
              onCheckedChange={(v) => onCompareChange(a.kind, v === true)}
            >
              <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
            </Checkbox>
            {AGENT_LABEL[a.kind]}
          </label>
        ))}
      </span>
      <p className="text-muted-fg text-xs">
        {t(canIsolate && hasRepo ? (comparing ? "delegate.compareOn" : "delegate.compareHint") : "delegate.compareUnavailable")}
      </p>
    </fieldset>
  );
}
