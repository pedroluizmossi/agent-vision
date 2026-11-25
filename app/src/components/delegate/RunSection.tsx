import { memo } from "react";
import { useTranslation } from "react-i18next";
import type { AgentKind, Preset, Task } from "@/api";
import type { Schedule } from "@/lib/delegate-form";
import { CompareAgents } from "./CompareAgents";
import { IsolationFields } from "./IsolationFields";
import { ScheduleFields } from "./ScheduleFields";
import { Section } from "./Section";

/** Execução: agenda e encadeamento, worktree e revisão, comparar com outros agents. */
export const RunSection = memo(function RunSection({
  schedule, scheduleInvalid, onScheduleChange, waitable, after, onAfterChange, isolated, canIsolate, hasRepo, comparing,
  onIsolateChange, agent, alsoTo, onCompareChange, presets, reviewWith, onReviewWithChange,
}: {
  schedule: Schedule | null;
  scheduleInvalid: boolean;
  onScheduleChange: (schedule: Schedule | null) => void;
  waitable: Task[];
  after: string | null;
  onAfterChange: (id: string | null) => void;
  isolated: boolean;
  canIsolate: boolean;
  hasRepo: boolean;
  comparing: boolean;
  onIsolateChange: (value: boolean) => void;
  agent: AgentKind;
  alsoTo: AgentKind[];
  onCompareChange: (agent: AgentKind, on: boolean) => void;
  presets: Preset[];
  reviewWith: string | null;
  onReviewWithChange: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("delegate.section.run")}>
      <ScheduleFields
        schedule={schedule}
        scheduleInvalid={scheduleInvalid}
        onScheduleChange={onScheduleChange}
        waitable={waitable}
        after={after}
        onAfterChange={onAfterChange}
      />
      <IsolationFields
        isolated={isolated}
        canIsolate={canIsolate}
        comparing={comparing}
        onIsolateChange={onIsolateChange}
        presets={presets}
        reviewWith={reviewWith}
        onReviewWithChange={onReviewWithChange}
      />
      <CompareAgents
        agent={agent}
        alsoTo={alsoTo}
        onCompareChange={onCompareChange}
        canIsolate={canIsolate}
        hasRepo={hasRepo}
        comparing={comparing}
      />
    </Section>
  );
});
