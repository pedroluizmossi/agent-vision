import { TaskMenu } from "@/components/menus/TaskMenu";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { isSettled, type Task } from "@/api";
import { useTaskActivity } from "@/lib/daemon";
import { conversationRoute } from "@/lib/chats";
import { liveLines } from "@/lib/live";
import { subagentRows, useCliSubagents } from "@/lib/cli-subagents";
import { useUserSettings } from "@/lib/settings-context";
import { compactCount, basename, duration, shortId } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { StatusBadge } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";
import { TaskWorkChip } from "@/components/WorkTrail";
import { waitText, waitsForYou, WaitReason } from "@/components/WaitReason";
import { StallBadge } from "@/components/StallBadge";
import { QuestionBadge } from "@/components/QuestionBadge";
import { CARD, type CardFrame, cardSize, FocusButton, SourceBadge, useStickToEnd } from "./card";
import { CliSubagentHelper, focusBody, HelperColumn, type HelperState, HelperStrip, SUBAGENT_HELPER, SUBTASK_LINGER_MS, SubtaskHelper } from "./helpers";
import { ActivityList } from "./ActivityList";

export function LiveCard({ task, subtasks, now, focused, roomy, compact, pin, projectName, onFocus }: {
  task: Task;
  subtasks: Task[];
  now: number;
} & CardFrame) {
  const { t } = useTranslation();
  const price = costText(taskParts(task), useCostDisplay());
  const { liveCardLines } = useUserSettings();
  const events = useTaskActivity(task.id, true).data ?? [];
  // No foco cabe mais histórico.
  const lines = liveLines(events, focused ? 80 : Number(liveCardLines));
  // Pela última linha: no teto de linhas, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${lines.at(-1)?.seq}:${lines.length}:${focused}`);
  // O que terminou segue na faixa pelo mesmo tempo de uma subtarefa.
  const subagents = subagentRows([], useCliSubagents(task).list).filter((row) =>
    row.status === "running" || now - Date.parse(row.subagent!.last_event_at) < SUBTASK_LINGER_MS);
  const helpers = subtasks.length + subagents.length;
  const helpersLabel = [
    subtasks.length > 0 && t("live.subtaskCount", { count: subtasks.length }),
    subagents.length > 0 && t("live.subagents", { count: subagents.length }),
  ].filter(Boolean).join(" · ");
  const stateOf = (sub: Task): HelperState => (!isSettled(sub.status) ? "active" : sub.status === "failed" ? "failed" : "done");
  return (
    <li data-compact={compact || undefined} aria-label={taskTitle(task)} data-flip-id={`task:${task.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className="border-line flex flex-wrap items-center gap-2 border-b px-3 py-2">
        <TaskMenu task={task}><TaskMark task={task} metadata showName size="md" status={task.status} />
        <TaskCli task={task} />
        <Link
          to={conversationRoute(task)}
          params={{ taskId: task.id }}
          className="min-w-0 flex-[1_1_9rem] truncate text-sm font-medium no-underline hover:underline"
        >
          {taskTitle(task)}
        </Link>
        <span className="text-muted-fg max-w-48 truncate text-xs">{[projectName ?? basename(task.cwd), task.model_used ?? task.model].filter(Boolean).join(" · ")}</span>
        <SourceBadge kind={task.chat ? "chat" : "task"} />
        {waitsForYou(task) ? <WaitReason task={task} /> : <StatusBadge status={task.status} />}
        <StallBadge task={task} />
        <QuestionBadge task={task} />
        {pin}
        <FocusButton name={taskTitle(task)} focused={focused} onFocus={onFocus} />
        <TaskWorkChip task={task} className="basis-full" /></TaskMenu>
      </div>
      {helpers > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={[...subtasks.map(stateOf), ...subagents.map((row) => SUBAGENT_HELPER[row.status])]}>
          {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} />)}
          {subagents.map((row) => <CliSubagentHelper key={row.key} task={task} row={row} now={now} />)}
        </HelperStrip>
      )}
      <div className={focusBody(focused && helpers > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs [&>li:last-child]:font-medium"
        >
          {!lines.length && !waitsForYou(task) && <li className="text-muted-fg">{waitText(task, t) ?? t("live.waiting")}</li>}
          <ActivityList lines={compact ? lines.slice(-1) : lines} compact={compact} />
        </ol>
        {focused && helpers > 0 && (
          <HelperColumn label={helpersLabel}>
            {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} panel />)}
            {subagents.map((row) => <CliSubagentHelper key={row.key} task={task} row={row} now={now} panel />)}
          </HelperColumn>
        )}
      </div>
      <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-2 border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="font-mono">{shortId(task.id)}</span>
        {task.tokens && <span>{t("live.tokens", { value: compactCount(task.tokens.input + task.tokens.output) })}</span>}
        <span>{duration(task, now)}{price ? ` · ${price}` : ""}</span>
      </div>
    </li>
  );
}
