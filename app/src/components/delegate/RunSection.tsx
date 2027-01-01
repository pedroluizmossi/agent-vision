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
  onIsolateChange, projectId, branch, baseBranch, onBaseBranchChange, agent, alsoTo, onCompareChange, presets, reviewWith, onReviewWithChange, planned,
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
  projectId: string | undefined;
  branch: string | null;
  baseBranch: string | null;
  onBaseBranchChange: (branch: string | null) => void;
  agent: AgentKind;
  alsoTo: AgentKind[];
  onCompareChange: (agent: AgentKind, on: boolean) => void;
  presets: Preset[];
  reviewWith: string | null;
  onReviewWithChange: (id: string | null) => void;
  planned: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("delegate.section.run")}>
      {!planned && (
        <ScheduleFields
          schedule={schedule}
          scheduleInvalid={scheduleInvalid}
          onScheduleChange={onScheduleChange}
          waitable={waitable}
          after={after}
          onAfterChange={onAfterChange}
        />
      )}
      <IsolationFields
        isolated={isolated}
        canIsolate={canIsolate}
        comparing={comparing}
        onIsolateChange={onIsolateChange}
        projectId={projectId}
        branch={branch}
        baseBranch={baseBranch}
        onBaseBranchChange={onBaseBranchChange}
        presets={presets}
        reviewWith={reviewWith}
        onReviewWithChange={onReviewWithChange}
      />
      {!planned && (
        <CompareAgents
          agent={agent}
          alsoTo={alsoTo}
          onCompareChange={onCompareChange}
          canIsolate={canIsolate}
          hasRepo={hasRepo}
          comparing={comparing}
        />
      )}
    </Section>
  );
});
