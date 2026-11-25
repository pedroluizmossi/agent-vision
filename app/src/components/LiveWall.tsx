import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { RadioIcon, SendIcon } from "lucide-react";
import { isTerminal, type ActiveSession, type Task } from "@/api";
import { useTaskActivity, useTasks } from "@/lib/daemon";
import { liveLines, minutesSince, type LiveLine } from "@/lib/live";
import { useActiveSessions } from "@/lib/sessions";
import { useUserSettings } from "@/lib/settings-context";
import { runCommand } from "@/lib/commands";
import { basename, cost, duration, elapsed, relative, shortId } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { waitText } from "./WaitReason";
import { StallBadge } from "./StallBadge";

/** Quantas tarefas terminadas o mural vazio lista. */
const RECENT_LIMIT = 5;
const CARD = "border-line flex h-72 min-w-0 flex-col rounded-lg border";

/**
 * Mural: tarefas ativas (atividade pelo WebSocket) e sessões locais das CLIs mexidas há pouco
 * (relidas a cada 30 s), lado a lado na mesma grade.
 */
export function LiveWall() {
  const { t } = useTranslation();
  const tasks = useTasks().data ?? [];
  const minutes = Number(useUserSettings().liveSessionMinutes);
  const sessionsQuery = useActiveSessions(minutes);
  // A sessão de uma tarefa do av já está no mural como a própria tarefa.
  const sessions = (sessionsQuery.data ?? []).filter((session) => !session.task_id);
  const [withSubtasks, setWithSubtasks] = usePersistentState("av.live.subtasks", true);
  const running = tasks.filter((task) => !isTerminal(task.status));
  const active = running.filter((task) => withSubtasks || !task.parent_id);
  const hasSubtasks = running.some((task) => task.parent_id);
  const busy = running.length > 0 || sessions.length > 0;
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!busy) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [busy]);

  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <RadioIcon aria-hidden className="text-running size-5" /> {t("live.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t("live.hint", { count: minutes })}</p>
        </div>
        {hasSubtasks && (
          <label className="flex items-center gap-2 text-sm">
            <Switch checked={withSubtasks} onCheckedChange={setWithSubtasks} aria-label={t("live.subtasks")}>
              <SwitchThumb />
            </Switch>
            {t("live.subtasks")}
          </label>
        )}
      </header>
      {sessionsQuery.isError && <p role="alert" className="text-failed text-sm">{t("live.sessionsError")}</p>}
      {!busy ? (
        !sessionsQuery.isPending && <LiveEmpty tasks={tasks} />
      ) : (
        <>
          {active.length === 0 && sessions.length === 0 && <p className="text-muted-fg text-sm">{t("live.onlySubtasks")}</p>}
          <ul aria-label={t("live.title")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(100%,22rem),1fr))]">
            {active.map((task) => <LiveCard key={task.id} task={task} now={now} />)}
            {sessions.map((session) => <SessionCard key={`${session.agent}:${session.id}`} session={session} now={now} />)}
          </ul>
        </>
      )}
    </section>
  );
}

/** Nada rodando: convite para delegar e as últimas tarefas que terminaram. */
function LiveEmpty({ tasks }: { tasks: Task[] }) {
  const { t } = useTranslation();
  const now = Date.now();
  const recent = tasks
    .filter((task) => task.status === "completed" || task.status === "failed")
    .sort((a, b) => (b.finished_at ?? b.created_at).localeCompare(a.finished_at ?? a.created_at))
    .slice(0, RECENT_LIMIT);
  return (
    <div className="flex flex-col items-center gap-6 py-10">
      <div className="flex max-w-md flex-col items-center gap-3 text-center">
        <span className="bg-muted text-muted-fg flex size-12 items-center justify-center rounded-pill">
          <RadioIcon aria-hidden className="size-6" />
        </span>
        <h2 className="text-base font-semibold">{t("live.emptyTitle")}</h2>
        <p className="text-muted-fg text-sm">{t("live.emptyText")}</p>
        <Button className="bg-primary text-primary-fg border-primary" onClick={() => runCommand("delegate")}>
          <SendIcon aria-hidden className="size-4" /> {t("live.delegate")}
        </Button>
      </div>
      {recent.length > 0 && (
        <section aria-labelledby="live-recent" className="flex w-full max-w-2xl flex-col gap-2">
          <h3 id="live-recent" className="text-muted-fg text-xs font-medium">{t("live.recent")}</h3>
          <ul aria-labelledby="live-recent" className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {recent.map((task) => (
              <li key={task.id}>
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.id }}
                  className="hover:bg-muted flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm no-underline"
                >
                  <StatusBadge status={task.status} />
                  <AgentChip agent={task.agent} />
                  <span className="min-w-0 flex-1 truncate">{taskTitle(task)}</span>
                  <time dateTime={task.finished_at ?? task.created_at} className="text-muted-fg shrink-0 text-xs tabular-nums">
                    {relative(task.finished_at ?? task.created_at, now)}
                  </time>
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** Selo que separa as tarefas do av das sessões abertas direto na CLI. */
function SourceBadge({ session }: { session?: boolean }) {
  const { t } = useTranslation();
  return (
    <span className="border-line text-muted-fg rounded-pill border px-2 py-px text-xs whitespace-nowrap">
      {session ? t("live.badgeSession") : t("live.badgeTask")}
    </span>
  );
}

function SessionCard({ session, now }: { session: ActiveSession; now: number }) {
  const { t } = useTranslation();
  const idle = minutesSince(session.last_event_at, now);
  const title = session.title || t("session.untitled");
  const lines = session.recent ?? [];
  const started = session.started_at ? Date.parse(session.started_at) : NaN;
  const end = useRef<HTMLLIElement>(null);
  useEffect(() => end.current?.scrollIntoView?.({ block: "nearest" }), [lines.length]);
  return (
    <li aria-label={title} className={CARD}>
      <Link
        to="/sessions/$agent/$sessionId"
        params={{ agent: session.agent, sessionId: session.id }}
        className="border-line hover:bg-muted flex flex-wrap items-center gap-2 border-b px-3 py-2 no-underline"
      >
        <AgentChip agent={session.agent} />
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{title}</span>
        <SourceBadge session />
        {idle < 1 && (
          <span
            role="img"
            aria-label={t("live.activeNow")}
            title={t("live.activeNow")}
            className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none"
          />
        )}
      </Link>
      <ol aria-label={t("live.activity")} className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 py-2 text-xs">
        {lines.length === 0 && <li className="text-muted-fg">{t("live.noLines")}</li>}
        {lines.map((line, i) => <Line key={i} line={line} />)}
        <li ref={end} aria-hidden />
      </ol>
      <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-3 border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="flex min-w-0 gap-2">
          {session.cwd && <span className="truncate font-mono" title={session.cwd}>{basename(session.cwd)}</span>}
          {session.model && <span className="truncate font-mono">{session.model}</span>}
        </span>
        <span className="flex shrink-0 gap-2">
          {Number.isFinite(started) && <span>{t("live.openFor", { duration: elapsed(now - started) })}</span>}
          <time dateTime={session.last_event_at}>{idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}</time>
        </span>
      </div>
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
    <li aria-label={taskTitle(task)} className={CARD}>
      <div className="border-line flex flex-wrap items-center gap-2 border-b px-3 py-2">
        <AgentChip agent={task.agent} />
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="min-w-0 flex-1 truncate text-sm font-medium no-underline hover:underline">
          {taskTitle(task)}
        </Link>
        <SourceBadge />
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

function Line({ line }: { line: Pick<LiveLine, "kind" | "text"> }) {
  const { t } = useTranslation();
  return (
    <li className={cx("break-words", line.kind === "error" && "text-failed", line.kind === "thinking" && "text-muted-fg italic")}>
      <span className="text-muted-fg me-1.5 font-medium">{t(`live.kind.${line.kind}`)}</span>
      <span className={cx(line.kind === "tool" && "font-mono")}>{line.text}</span>
    </li>
  );
}
