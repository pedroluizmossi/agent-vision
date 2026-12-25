import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { AGENT_LABEL, type Task } from "@/api";
import { useUserSettings } from "@/lib/settings-context";
import { TaskGithubLinks } from "./TaskGithubLinks";
import { TaskFace } from "./TaskFace";
import { StatusBadge } from "./StatusBadge";
import { CopyButton } from "./CopyButton";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { runningBackground } from "@/lib/background";
import { useAgentFeature, useAgents, useModelName, useTaskEvents } from "@/lib/daemon";
import { cost, count } from "@/lib/format";
import { descendants } from "@/lib/task-tree";
import { BotOriginMeta } from "./bots/BotOrigin";
import { ChatBackground } from "./ChatBackground";
import { ConversationDetails } from "./ConversationDetails";
import { Meta } from "./DetailMeta";
import { ContextMeter } from "./DetailSections";
import { TaskDuration, TreeDuration } from "./LiveTime";
import { TaskModelUsage } from "./TaskModelUsage";
import { cacheHitPercent } from "./TokenBreakdown";
import { TaskNotes } from "./TaskNotes";
import { TaskPullCard } from "./TaskPullCard";
import { TaskMcp } from "./TaskMcp";
import { TaskTools } from "./TaskTools";
import { TaskTree } from "./TaskTree";

export function TaskDetails({ task, messages, tree, environment, children }: {
  task: Task;
  messages: ReadonlyArray<UIMessage>;
  tree: Task[];
  environment?: ReactNode;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const has = useAgentFeature();
  const model = task.model_used ?? task.model;
  const allAccounts = useAgents().data?.find((a) => a.kind === task.agent)?.accounts;
  const showAccount = !!task.account && allAccounts !== undefined && (allAccounts.length !== 1 || allAccounts[0]!.name !== task.account);
  const modelName = useModelName(task.agent, model, task.account);
  const { status } = task;
  const events = useTaskEvents(task.id).data;
  const alive = useMemo(() => new Set(runningBackground({ status }, events).map((item) => item.task_id)), [status, events]);
  const { detailIdentity, detailModelId, detailTokens } = useUserSettings();
  const displayModel = modelName || model || t("task.defaultModel");
  const below = descendants(tree, task.id);
  const branch = [task, ...below];
  const costMode = useCostDisplay();
  const shownCost = costText(taskParts(task), costMode);
  const spentText = task.cost_usd == null ? null
    : task.cost_estimated ? t("task.costEstimated", { cost: cost(task.cost_usd) }) : cost(task.cost_usd);
  const split = costMode === "equivalent" && task.cost_usd != null && task.api_equivalent_usd != null;
  const treeCost = branch.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), 0);
  const treeEstimated = costMode === "equivalent" && branch.some((other) => (other.api_equivalent_usd ?? 0) > 0);
  const cacheHit = detailTokens && task.tokens ? cacheHitPercent(task.tokens) : null;

  return (
    <ConversationDetails cwd={task.cwd} worktree={task.worktree} messages={messages} taskId={task.id} running={task.status === "running"} subagentsAlive={alive} stopSubagentsIn={has(task.agent, "stop_background") ? task.id : undefined}
      identity={
        <div className="flex items-center gap-2">
          <TaskFace task={task} size="md" status={task.status} metadata />
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center justify-between gap-1 text-sm font-semibold">
              {AGENT_LABEL[task.agent]}
              <StatusBadge status={task.status} className="text-xs font-normal" />
            </div>
            <div className="text-muted-fg flex items-center gap-1 text-xs">
              <span className="truncate" title={model || displayModel}>{displayModel}</span>
              {model && <CopyButton text={model} label={t("details.model")} className="shrink-0" />}
            </div>
            {detailModelId && model && model !== displayModel && <code className="text-muted-fg block wrap-anywhere text-xs">{model}</code>}
          </div>
        </div>
      }
      sections={{
        github: <TaskGithubLinks task={task} />,
        background: <ChatBackground task={task} />,
        tree: <TaskTree task={task} tasks={tree} />,
        tools: <TaskTools task={task} />,
        mcp: <TaskMcp key={task.id} task={task} />,
        notes: <TaskNotes key={task.id} task={task} />,
      }}
      environment={<>
        <BotOriginMeta task={task} />
        {showAccount && (
          <Meta label={t("chat.account")} wide
            value={`${allAccounts.find((a) => a.name === task.account)?.label || task.account}${task.chosen_by?.account ? ` · ${t(`run.source.${task.chosen_by.account}`)}` : ""}`} />
        )}
        {!detailIdentity && <Meta label={t("task.model")} wide value={detailModelId ? model || displayModel : displayModel}
          copy={model ? { text: model, label: t("details.model") } : undefined} />}
        <Meta label={t("task.autonomy")} value={t(`task.autonomy.${task.autonomy}`)} />
        <Meta label={t("details.turn")} value={<TaskDuration task={task} />} />
        {below.length > 0 && branch.some((other) => other.started_at) && (
          <Meta label={t("task.treeDuration")} value={<TreeDuration tasks={branch} />} />
        )}
        {environment}
      </>}
      pull={<TaskPullCard task={task} />}
      usage={<>
        <ContextMeter context={task.context} />
        <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
          {shownCost && <Meta label={t("task.cost")} value={costMode === "spent" ? spentText : shownCost} />}
          {split && <Meta label={t("task.spent")} value={spentText} />}
          {cacheHit != null && task.tokens && (
            <Meta
              label={t("task.cacheHit")}
              value={
                <span title={t("task.cacheHitHint", { cached: count(task.tokens.cached ?? 0), input: count(task.tokens.input) })}>
                  {cacheHit}%
                </span>
              }
            />
          )}
          {task.api_equivalent_usd != null && (costMode === "spent" || split) && (
            <Meta label={t("task.apiEquivalent")} value={t("task.apiEquivalentValue", { cost: cost(task.api_equivalent_usd) })} wide />
          )}
          {below.some((other) => taskCost(other, costMode) != null) && (
            <Meta label={t("task.treeCost")} value={`${treeEstimated ? "~" : ""}${cost(treeCost)}`} />
          )}
          {detailTokens && <TaskModelUsage task={task} />}
        </dl>
      </>}
    >
      {children}
    </ConversationDetails>
  );
}
