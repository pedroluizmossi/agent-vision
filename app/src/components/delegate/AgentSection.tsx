import { memo } from "react";
import { useTranslation } from "react-i18next";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { isAgentKind, type AgentKind, type Autonomy } from "@/api";
import { useAgents } from "@/lib/daemon";
import { AUTONOMIES } from "@/lib/autonomy";
import { AGENT_BRAND } from "@/lib/brands";
import type { useRunAccount } from "@/lib/run-choice";
import { AccountField } from "@/components/AccountPicker";
import { ModelFields } from "@/components/ModelFields";
import { BrandDot } from "@/components/StatusBadge";
import { Section } from "./Section";
import { AgentFace } from "@/components/TaskFace";

/** Agent, conta do Claude Code, modelo e autonomia. */
export const AgentSection = memo(function AgentSection({
  agent, onAgentChange, catalogEnabled, model, effort, autonomy, onModelChange, onEffortChange, onAutonomyChange,
  run, onAccountChange,
}: {
  agent: AgentKind;
  onAgentChange: (agent: AgentKind) => void;
  catalogEnabled: boolean;
  model: string | null;
  effort: string | null;
  autonomy: Autonomy;
  onModelChange: (model: string | null) => void;
  onEffortChange: (effort: string | null) => void;
  onAutonomyChange: (autonomy: Autonomy) => void;
  run: ReturnType<typeof useRunAccount>;
  onAccountChange: (account: string) => void;
}) {
  const { t } = useTranslation();
  const { data: agents = [] } = useAgents();
  return (
    <Section title={t("delegate.section.agent")}>
      <FieldSet>
        <FieldLegend>{t("delegate.agent")}</FieldLegend>
        <SegmentedControl
          aria-label={t("delegate.agent")}
          value={agent}
          onValueChange={(v) => isAgentKind(v) && onAgentChange(v)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          {agents.map((a) => (
            <SegmentedControlItem
              key={a.kind}
              value={a.kind}
              disabled={!a.available}
              className="h-auto min-w-0 flex-1 flex-col gap-0 py-1.5"
            >
              <span className="inline-flex max-w-full items-center gap-1.5 truncate font-medium">
                <AgentFace agent={a.kind} size="xs" fallback={<BrandDot brand={AGENT_BRAND[a.kind]} />} />
                {a.label}
              </span>
              <span className="text-muted-fg max-w-full truncate font-mono text-xs">
                {a.available ? a.binary : t("delegate.notInstalled")}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </FieldSet>

      <AccountField run={run} onChange={onAccountChange} />

      <ModelFields
        agent={agent}
        account={run.account}
        enabled={catalogEnabled}
        model={model}
        effort={effort}
        onModelChange={onModelChange}
        onEffortChange={onEffortChange}
      />

      <FieldSet>
        <FieldLegend>{t("delegate.autonomy")}</FieldLegend>
        <SegmentedControl
          aria-label={t("delegate.autonomy")}
          value={autonomy}
          onValueChange={(v) => v && onAutonomyChange(v as Autonomy)}
          className="w-full"
        >
          <SegmentedControlIndicator />
          {AUTONOMIES.map((id) => (
            <SegmentedControlItem key={id} value={id} className="flex-1">
              {t(`delegate.autonomy.${id}`)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription>{t(`delegate.autonomyHint.${autonomy}`)}</FieldDescription>
      </FieldSet>
    </Section>
  );
});
