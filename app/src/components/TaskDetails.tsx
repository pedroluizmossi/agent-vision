import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import type { Task } from "@/api";
import { modelBrand } from "@/lib/brands";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useModelName } from "@/lib/daemon";
import { cost } from "@/lib/format";
import { descendants } from "@/lib/task-tree";
import { ChatBackground } from "./ChatBackground";
import { ConversationDetails } from "./ConversationDetails";
import { Meta } from "./DetailMeta";
import { ContextMeter } from "./DetailSections";
import { TaskDuration, TreeDuration } from "./LiveTime";
import { TaskModelUsage } from "./TaskModelUsage";
import { TaskNotes } from "./TaskNotes";
import { TaskTools } from "./TaskTools";
import { TaskTree } from "./TaskTree";
import { TokenBreakdown } from "./TokenBreakdown";

export function TaskDetails({ task, messages, tree, environment, children }: {
  task: Task;
  messages: ReadonlyArray<UIMessage>;
  tree: Task[];
  environment?: ReactNode;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const model = task.model_used ?? task.model;
  const modelName = useModelName(task.agent, model);
  const below = descendants(tree, task.id);
  const branch = [task, ...below];
  const costMode = useCostDisplay();
  const shownCost = costText(taskParts(task), costMode);
  const spentText = task.cost_usd == null ? null
    : task.cost_estimated ? t("task.costEstimated", { cost: cost(task.cost_usd) }) : cost(task.cost_usd);
  const split = costMode === "equivalent" && task.cost_usd != null && task.api_equivalent_usd != null;
  const treeCost = branch.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), 0);
  const treeEstimated = costMode === "equivalent" && branch.some((other) => (other.api_equivalent_usd ?? 0) > 0);

  return (
    <ConversationDetails cwd={task.cwd} worktree={task.worktree} messages={messages} taskId={task.id}
      environment={<>
        {task.account && <Meta label={t("chat.account")} value={task.account} wide />}
        <Meta
          label={t("task.model")}
          value={modelName ? (modelName !== model ? `${modelName} (${model})` : modelName) : model || t("task.defaultModel")}
          brand={modelBrand(task.agent, model)}
          wide
        />
        <Meta label={t("task.autonomy")} value={t(`task.autonomy.${task.autonomy}`)} />
        <Meta label={t("task.duration")} value={<TaskDuration task={task} />} />
        {below.length > 0 && branch.some((other) => other.started_at) && (
          <Meta label={t("task.treeDuration")} value={<TreeDuration tasks={branch} />} />
        )}
        {environment}
      </>}
      usage={<>
        <ContextMeter context={task.context} />
        <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
          {shownCost && <Meta label={t("task.cost")} value={costMode === "spent" ? spentText : shownCost} />}
          {split && <Meta label={t("task.spent")} value={spentText} />}
          {task.api_equivalent_usd != null && (costMode === "spent" || split) && (
            <Meta label={t("task.apiEquivalent")} value={t("task.apiEquivalentValue", { cost: cost(task.api_equivalent_usd) })} wide />
          )}
          {below.some((other) => taskCost(other, costMode) != null) && (
            <Meta label={t("task.treeCost")} value={`${treeEstimated ? "~" : ""}${cost(treeCost)}`} />
          )}
          {task.tokens && <Meta label={t("task.tokens")} value={<TokenBreakdown tokens={task.tokens} />} wide />}
          <TaskModelUsage task={task} />
        </dl>
      </>}
    >
      <ChatBackground task={task} />
      <TaskTree task={task} tasks={tree} />
      {children}
      <TaskTools task={task} />
      <TaskNotes task={task} />
    </ConversationDetails>
  );
}
