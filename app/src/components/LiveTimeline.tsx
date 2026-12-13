import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ClockIcon } from "lucide-react";
import type { ActiveSession, Task } from "@/api";
import { taskActivityQuery } from "@/lib/daemon";
import { dateTime, timeOfDay } from "@/lib/format";
import { liveLines, toolAction, toolDetail } from "@/lib/live";
import { taskTitle } from "@/lib/task-actions";
import { plainText } from "@/lib/work-item-list";
import { defineControl } from "@/lib/control-actions";

const focusAction = defineControl("liveTimeline.focus", "contextMenu.actions");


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
      key: `task:${task.id}`, title: taskTitle(task), lines: liveLines(events[i].data ?? []),
      start: task.started_at,
    })),
    ...sessions.map((session) => ({
      key: `session:${session.agent}:${session.id}`, title: session.title || t("session.untitled"),
      lines: session.recent ?? [], start: session.started_at,
    })),
  ];
  const entries = sources.flatMap(({ key, title, lines, start }) => {
    const items = lines.flatMap((line, index) => {
      if (!line.at || !Number.isFinite(Date.parse(line.at))) return [];
      const label = line.kind === "tool"
        ? [t(`live.tool.${toolAction(line.text)}`), toolDetail(line.text)].filter(Boolean).join(" · ")
        : plainText(line.text);
      return [{ key, title, at: line.at, label, index }];
    });
    if (start && Number.isFinite(Date.parse(start))) items.unshift({ key, title, at: start, label: t("live.started"), index: -1 });
    return items;
  }).sort((a, b) => Date.parse(b.at) - Date.parse(a.at) || b.index - a.index).slice(0, 8);
  if (!entries.length) return null;
  return (
    <section aria-label={t("live.timeline")} className="border-line min-w-0 rounded-lg border p-4">
      <h2 className="mb-3 flex items-center gap-2 text-sm font-semibold">
        <ClockIcon aria-hidden className="text-muted-fg size-4" />{t("live.timeline")}
      </h2>
      <ol className="divide-line divide-y">
        {entries.map(({ key, at, label, title, index }) => (
          <li key={`${key}:${at}:${index}`}>
            <button type="button" {...focusAction.button(() => focus(key))} className="hover:bg-muted flex w-full gap-3 rounded-md p-2 text-start text-xs">
              <time className="text-muted-fg tabular-nums" dateTime={at} title={dateTime(at)}>{timeOfDay(at)}</time>
              <span className="min-w-0">
                <span className="block truncate font-medium">{label}</span>
                <span className="text-muted-fg block truncate">{title}</span>
              </span>
            </button>
          </li>
        ))}
      </ol>
    </section>
  );
}
