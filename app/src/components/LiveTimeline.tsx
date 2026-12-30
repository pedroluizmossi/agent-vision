import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ClockIcon } from "lucide-react";
import { AGENT_LABEL, type ActiveSession, type Task } from "@/api";
import { AgentFace, TaskFace } from "@/components/TaskFace";
import { taskActivityQuery } from "@/lib/daemon";
import { dateTime, timeOfDay } from "@/lib/format";
import { liveLines, toolAction, toolDetail } from "@/lib/live";
import { taskTitle } from "@/lib/task-actions";
import { plainText } from "@/lib/work-item-list";
import { PlainButton } from "@/components/PlainButton";

export function LiveTimeline({ tasks, sessions, focus }: {
  tasks: Task[];
  sessions: ActiveSession[];
  focus: (key: string) => void;
}) {
  const { t } = useTranslation();
  // Observa o cache dos cartões sem repetir a consulta.
  const events = useQueries({
    queries: tasks.map((task) => ({ ...taskActivityQuery(task.id), enabled: false })),
  });
  const sources = [
    ...tasks.map((task, i) => ({
      key: `task:${task.id}`,
      title: taskTitle(task),
      agent: task.agent,
      task,
      lines: liveLines(events[i].data ?? []),
      start: task.started_at,
    })),
    ...sessions.map((session) => ({
      key: `session:${session.agent}:${session.id}`,
      title: session.title || t("session.untitled"),
      agent: session.agent,
      task: undefined as Task | undefined,
      lines: session.recent ?? [],
      start: session.started_at,
    })),
  ];
  const entries = sources.flatMap(({ key, title, agent, task, lines, start }) => {
    const items = lines.flatMap((line, index) => {
      if (!line.at || !Number.isFinite(Date.parse(line.at))) return [];
      const label = line.kind === "tool"
        ? [t(`live.tool.${toolAction(line.text)}`), toolDetail(line.text)].filter(Boolean).join(" · ")
        : plainText(line.text);
      return [{ key, title, agent, task, at: line.at, label, index }];
    });
    if (start && Number.isFinite(Date.parse(start))) {
      items.unshift({ key, title, agent, task, at: start, label: t("live.started"), index: -1 });
    }
    return items;
  }).sort((a, b) => Date.parse(b.at) - Date.parse(a.at) || b.index - a.index).slice(0, 8);
  if (!entries.length) return null;
  return (
    <section aria-label={t("live.timeline")} className="border-line min-w-0 rounded-lg border p-4">
      <h2 className="mb-3 flex items-center gap-2 text-sm font-semibold">
        <ClockIcon aria-hidden className="text-muted-fg size-4" />{t("live.timeline")}
      </h2>
      <ol className="divide-line divide-y">
        {entries.map(({ key, at, label, title, agent, task, index }) => (
          <li key={`${key}:${at}:${index}`}>
            <PlainButton onClick={() => focus(key)} className="hover:bg-muted flex w-full gap-3 rounded-md p-2 text-start text-xs">
              <time className="text-muted-fg shrink-0 tabular-nums" dateTime={at} title={dateTime(at)}>{timeOfDay(at)}</time>
              <span className="min-w-0 flex-1">
                <span className="block truncate font-medium">{label}</span>
                <span className="text-muted-fg mt-0.5 flex min-w-0 items-center gap-1.5">
                  {task ? <TaskFace task={task} size="xs" /> : <AgentFace agent={agent} size="xs" />}
                  <span className="text-fg/80 shrink-0 font-medium">{AGENT_LABEL[agent]}</span>
                  <span aria-hidden>·</span>
                  <span className="min-w-0 truncate">{title}</span>
                </span>
              </span>
            </PlainButton>
          </li>
        ))}
      </ol>
    </section>
  );
}
