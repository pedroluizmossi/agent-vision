import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "@/components/DesktopBadge";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { HourglassIcon } from "lucide-react";
import type { ActiveSession } from "@/api";
import { byStart, minutesSince } from "@/lib/live";
import { backgroundCount } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { count, basename, elapsed } from "@/lib/format";
import { cx } from "@/lib/cx";
import { AgentChip } from "@/components/StatusBadge";
import { AgentFace } from "@/components/TaskFace";
import { CARD, type CardFrame, cardSize, FocusButton, SourceBadge, useStickToEnd } from "./card";
import { focusBody, HelperColumn, helperLink, HelperPanel, HelperRow, type HelperState, HelperStrip } from "./helpers";
import { ActivityList } from "./ActivityList";

export function SessionCard({ session, now, focused, roomy, compact, pin, projectName, onFocus }: { session: ActiveSession; now: number } & CardFrame) {
  const { t } = useTranslation();
  const idle = minutesSince(session.last_event_at, now);
  const title = session.title || t("session.untitled");
  const { liveCardLines } = useUserSettings();
  const recent = session.recent ?? [];
  // Fora do foco, só as últimas; no foco, tudo o que o daemon mandou.
  const lines = focused ? recent : recent.slice(-Number(liveCardLines));
  const calls = lines.filter((line) => line.kind === "tool").length;
  const started = session.started_at ? Date.parse(session.started_at) : NaN;
  // Pela última linha, e não só pela quantidade: no teto, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${recent.length}:${lines.at(-1)?.text}:${focused}`);
  // Subagentes também na ordem do início, e não da última atividade.
  const children = [...(session.children ?? [])].sort(byStart).map((child) => {
    const childIdle = minutesSince(child.last_event_at, now);
    return {
      key: child.id,
      state: (childIdle < 1 ? "active" : "idle") as HelperState,
      title: child.title || t("session.untitled"),
      meta: child.model,
      time: childIdle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: childIdle }),
      lines: child.recent ?? [],
      link: (label: ReactNode) => (
        <SessionMenu session={{ agent: session.agent, id: child.id }}><Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: child.id }} className={helperLink}>
          {label}
        </Link></SessionMenu>
      ),
    };
  });
  const helpersLabel = t("live.subagents", { count: children.length });
  return (
    <li data-compact={compact || undefined} aria-label={title} data-flip-id={`session:${session.agent}:${session.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className={cx("border-line flex items-center gap-1 pe-1.5", (!compact || lines.length > 0) && "border-b")}>
        <SessionMenu session={session}><Link
          to="/sessions/$agent/$sessionId"
          params={{ agent: session.agent, sessionId: session.id }}
          className="hover:bg-muted flex min-w-0 flex-1 flex-wrap items-center gap-2 px-3 py-2 no-underline"
        >
          <AgentFace agent={session.agent} size="xs" />
          <AgentChip agent={session.agent} />
          <span className="min-w-0 flex-[1_1_9rem] truncate text-sm font-medium">{title}</span>
          {session.cwd && <span className="text-muted-fg max-w-40 truncate text-xs" title={session.cwd}>{projectName ?? basename(session.cwd)}</span>}
          {session.model && <span className="text-muted-fg max-w-40 truncate font-mono text-xs">{session.model}</span>}
          {session.desktop?.effort && <span className="text-muted-fg text-xs">{session.desktop.effort}</span>}
          {session.desktop && <DesktopBadge desktop={session.desktop} />}
          {compact ? (
            <time className="text-muted-fg text-xs tabular-nums" dateTime={session.last_event_at}>
              {idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}
            </time>
          ) : !session.desktop && <SourceBadge kind="session" />}
          {session.phase === "background" && (
            <span
              title={t("live.sessionBackgroundHint", { count: backgroundCount(session) })}
              className="text-running inline-flex items-center gap-1 text-xs"
            >
              <HourglassIcon aria-hidden className="size-3" />
              <span aria-hidden>{t("live.sessionPhase.background", { count: backgroundCount(session) })}</span>
              <span className="sr-only">{t("live.sessionBackgroundHint", { count: backgroundCount(session) })}</span>
            </span>
          )}
          {session.phase && session.phase !== "background" && (
            <span className={session.phase === "running" ? "text-running text-xs" : "text-muted-fg text-xs"}>
              {t(`live.sessionPhase.${session.phase}`)}
            </span>
          )}
          {session.phase === "running" && <span aria-hidden className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none" />}
          {!session.phase && idle < 1 && (
            <span
              role="img"
              aria-label={t("live.activeNow")}
              title={t("live.activeNow")}
              className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none"
            />
          )}
        </Link></SessionMenu>
        {pin}
        <FocusButton name={title} focused={focused} onFocus={onFocus} />
      </div>
      {children.length > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={children.map((c) => c.state)}>
          {children.map(({ key, lines: childLines, link, ...row }) => (
            <HelperRow key={key} flipId={key} {...row} last={childLines.at(-1)?.text}>{link}</HelperRow>
          ))}
        </HelperStrip>
      )}
      {(!compact || lines.length > 0) && <div className={focusBody(focused && children.length > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs [&>li:last-child]:font-medium"
        >
          {lines.length === 0 && <li className="text-muted-fg">{t("live.noLines")}</li>}
          <ActivityList lines={compact ? lines.slice(-1) : lines} compact={compact} />
        </ol>
        {focused && children.length > 0 && (
          <HelperColumn label={helpersLabel}>
            {children.map(({ key, link, ...panel }) => (
              <HelperPanel key={key} flipId={key} {...panel} empty={t("live.noLines")}>{link}</HelperPanel>
            ))}
          </HelperColumn>
        )}
      </div>}
      {!compact && <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-3 border-t px-3 py-1.5 text-xs tabular-nums">
        <span>{calls > 0 && <>{t("live.calls")} · {count(calls)}</>}</span>
        <span className="flex shrink-0 gap-2">
          {session.phase !== "ended" && Number.isFinite(started) && <span>{t("live.openFor", { duration: elapsed(now - started) })}</span>}
          <time dateTime={session.last_event_at}>{idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}</time>
        </span>
      </div>}
    </li>
  );
}
