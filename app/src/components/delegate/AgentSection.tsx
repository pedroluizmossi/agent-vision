import { memo } from "react";
import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { isAgentKind, type AgentKind, type Autonomy } from "@/api";
import { useAgents } from "@/lib/daemon";
import { AUTONOMIES, type AskBlock } from "@/lib/autonomy";
import { cx } from "@/lib/cx";
import { AGENT_BRAND } from "@/lib/brands";
import { ModelFields } from "@/components/ModelFields";
import { BrandDot } from "@/components/StatusBadge";
import { Section } from "./Section";
import { AgentFace } from "@/components/TaskFace";

/** Agent, conta do Claude Code, modelo e autonomia. */
export const AgentSection = memo(function AgentSection({
  agent, onAgentChange, catalogEnabled, model, effort, autonomy, onModelChange, onEffortChange, onAutonomyChange,
  account, onAccountChange, askBlocked = null,
}: {
  /** Por que "Perguntar" não vale para este envio: a opção fica desabilitada, com o motivo escrito. */
  askBlocked?: AskBlock | null;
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
  const ompEdit = agent === "omp" && autonomy === "edit";
  // "Perguntar" escolhido onde não vale: o daemon recusa o envio, e o aviso diz por quê antes.
  const blockedAsk = autonomy === "ask" && askBlocked != null;
  const warn = autonomy === "full" || ompEdit || blockedAsk;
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
            <SegmentedControlItem
              key={id}
              value={id}
              disabled={id === "ask" && askBlocked != null}
              title={id === "ask" && askBlocked ? t(`autonomy.askBlocked.${askBlocked}`) : undefined}
              className="flex-1"
            >
              {t(`delegate.autonomy.${id}`)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <FieldDescription
          className={warn ? "text-cancelled flex items-center gap-1.5" : undefined}
        >
          {warn && <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" />}
          {blockedAsk
            ? t(`autonomy.askBlocked.${askBlocked}`)
            : t(ompEdit ? "delegate.ompEditHint" : `delegate.autonomyHint.${autonomy}`)}
        </FieldDescription>
        {/* A opção desabilitada não recebe foco: o motivo fica escrito, não só no `title`. */}
        {askBlocked && !blockedAsk && (
          <p className="text-muted-fg text-xs">
            {t("autonomy.askUnavailable", { reason: t(`autonomy.askBlocked.${askBlocked}`) })}
          </p>
        )}
      </FieldSet>
    </Section>
  );
});
