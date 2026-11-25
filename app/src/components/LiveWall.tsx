import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { RadioIcon } from "lucide-react";
import { isTerminal, type ActiveSession, type Task } from "@/api";
import { useTaskActivity, useTasks } from "@/lib/daemon";
import { liveLines, minutesSince, type LiveLine } from "@/lib/live";
import { useActiveSessions } from "@/lib/sessions";
import { basename, cost, duration, shortId } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { waitText } from "./WaitReason";
import { StallBadge } from "./StallBadge";

/** Mural: a conversa recente de cada tarefa ativa, lado a lado, atualizada pelo WebSocket. */
export function LiveWall() {
  const { t } = useTranslation();
  const tasks = useTasks().data ?? [];
  const [withSubtasks, setWithSubtasks] = usePersistentState("av.live.subtasks", true);
  const active = tasks.filter((task) => !isTerminal(task.status) && (withSubtasks || !task.parent_id));
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (active.length === 0) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active.length]);

  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="flex items-center gap-2 text-xl font-semibold">
          <RadioIcon aria-hidden className="text-running size-5" /> {t("live.title")}
        </h1>
        <label className="flex items-center gap-2 text-sm">
          <Switch checked={withSubtasks} onCheckedChange={setWithSubtasks} aria-label={t("live.subtasks")}>
            <SwitchThumb />
          </Switch>
          {t("live.subtasks")}
        </label>
      </header>
      {active.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("live.empty")}</p>
      ) : (
        <ul aria-label={t("live.title")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(100%,22rem),1fr))]">
          {active.map((task) => <LiveCard key={task.id} task={task} now={now} />)}
        </ul>
      )}
      <ActiveSessions />
    </section>
  );
}

/** Sessões locais das CLIs mexidas nos últimos 5 min, relidas a cada 30 s. */
function ActiveSessions() {
  const { t } = useTranslation();
  const query = useActiveSessions(5);
  const sessions = query.data ?? [];
  const now = Date.now();
  return (
    <section aria-labelledby="live-sessions" className="flex flex-col gap-2">
      <div>
        <h2 id="live-sessions" className="text-sm font-medium">{t("live.sessions")}</h2>
        <p className="text-muted-fg text-xs">{t("live.sessionsHint")}</p>
      </div>
      {query.isError ? (
        <p role="alert" className="text-failed text-sm">{t("live.sessionsError")}</p>
      ) : sessions.length === 0 ? (
        !query.isPending && <p className="text-muted-fg text-sm">{t("live.noSessions")}</p>
      ) : (
        <ul aria-labelledby="live-sessions" className="border-line divide-line flex flex-col divide-y rounded-lg border">
          {sessions.map((session) => <ActiveSessionRow key={`${session.agent}:${session.id}`} session={session} now={now} />)}
        </ul>
      )}
    </section>
  );
}

function ActiveSessionRow({ session, now }: { session: ActiveSession; now: number }) {
  const { t } = useTranslation();
  const minutes = minutesSince(session.last_event_at, now);
  const title = session.title || t("session.untitled");
  return (
    <li>
      <Link
        to="/sessions/$agent/$sessionId"
        params={{ agent: session.agent, sessionId: session.id }}
        className="hover:bg-muted flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm"
      >
        <AgentChip agent={session.agent} />
        <span className="min-w-0 flex-1 truncate font-medium">{title}</span>
        {session.cwd && (
          <span className="text-muted-fg max-w-48 truncate font-mono text-xs" title={session.cwd}>{basename(session.cwd)}</span>
        )}
        <time dateTime={session.last_event_at} className="text-muted-fg shrink-0 text-xs tabular-nums">
          {minutes < 1 ? t("live.justNow") : t("live.minutesAgo", { count: minutes })}
        </time>
      </Link>
    </li>
  );
}

function LiveCard({ task, now }: { task: Task; now: number }) {
  const { t } = useTranslation();
  const events = useTaskActivity(task.id, true).data ?? [];
  const lines = liveLines(events);
  const end = useRef<HTMLLIElement>(null);
  useEffect(() => end.current?.scrollIntoView?.({ block: "nearest" }), [lines.length]);
  return (
    <li aria-label={taskTitle(task)} className="border-line flex h-72 min-w-0 flex-col rounded-lg border">
      <div className="border-line flex flex-wrap items-center gap-2 border-b px-3 py-2">
        <AgentChip agent={task.agent} />
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="min-w-0 flex-1 truncate text-sm font-medium">
          {taskTitle(task)}
        </Link>
        <StatusBadge status={task.status} />
        <StallBadge task={task} />
      </div>
      <ol aria-label={t("live.activity")} className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 py-2 text-xs">
        {lines.length === 0 && <li className="text-muted-fg">{waitText(task, t) ?? t("live.waiting")}</li>}
        {lines.map((line) => <Line key={line.seq} line={line} />)}
        <li ref={end} aria-hidden />
      </ol>
      <div className="border-line text-muted-fg flex justify-between border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="font-mono">{shortId(task.id)}</span>
        <span>{duration(task, now)}{task.cost_usd != null ? ` · ${cost(task.cost_usd)}` : ""}</span>
      </div>
    </li>
  );
}

function Line({ line }: { line: LiveLine }) {
  const { t } = useTranslation();
  return (
    <li className={cx("break-words", line.kind === "error" && "text-failed", line.kind === "thinking" && "text-muted-fg italic")}>
      <span className="text-muted-fg me-1.5 font-medium">{t(`live.kind.${line.kind}`)}</span>
      <span className={cx(line.kind === "tool" && "font-mono")}>{line.text}</span>
    </li>
  );
}
