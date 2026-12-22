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
import { cx } from "@/lib/cx";
import { AGENT_BRAND } from "@/lib/brands";
import { ModelFields } from "@/components/ModelFields";
import { BrandDot } from "@/components/StatusBadge";
import { Section } from "./Section";
import { AgentFace } from "@/components/TaskFace";

/** Agent, conta do Claude Code, modelo e autonomia. */
export const AgentSection = memo(function AgentSection({
  agent, onAgentChange, catalogEnabled, model, effort, autonomy, onModelChange, onEffortChange, onAutonomyChange,
  account, onAccountChange,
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
  account: string | null;
  onAccountChange: (account: string | null) => void;
}) {
  const { t } = useTranslation();
  const { data: agents = [] } = useAgents();
  // Só com mais de uma conta do Claude Code; a primeira é a do daemon (vai como `null`).
  const accounts = agent === "claude_code" ? agents.find((a) => a.kind === agent)?.accounts ?? [] : [];
  const names = accounts.map((a) => a.name);
  const currentAccount = account && names.includes(account) ? account : names[0];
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

      {accounts.length > 1 && (
        <FieldSet>
          <FieldLegend>{t("delegate.account")}</FieldLegend>
          <SegmentedControl
            aria-label={t("delegate.account")}
            value={currentAccount}
            onValueChange={(v) => v && onAccountChange(v === names[0] ? null : v)}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {accounts.map((a) => (
              <SegmentedControlItem key={a.name} value={a.name} title={a.name}
                className={cx("min-w-0 flex-1 truncate text-xs", !a.label && "font-mono")}>
                {a.label || a.name}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          <FieldDescription>{t("delegate.accountHint")}</FieldDescription>
        </FieldSet>
      )}

      <ModelFields
        agent={agent}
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
