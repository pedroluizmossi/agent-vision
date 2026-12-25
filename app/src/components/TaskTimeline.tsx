import { useEffect, useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangleIcon,
  BanIcon,
  BellIcon,
  BrainIcon,
  CircleHelpIcon,
  CpuIcon,
  FlagIcon,
  FoldVerticalIcon,
  GitMergeIcon,
  HourglassIcon,
  InboxIcon,
  PowerOffIcon,
  RefreshCwIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  MessageSquareIcon,
  RotateCcwIcon,
  ShieldQuestionIcon,
  SquareTerminalIcon,
  UserIcon,
  WrenchIcon,
  type LucideIcon,
} from "lucide-react";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import {
  Waterfall,
  WaterfallBar,
  WaterfallCell,
  WaterfallColumnHeader,
  WaterfallHeaderRow,
  WaterfallRow,
  WaterfallRowHeader,
} from "@ui-sdk/react/waterfall";
import { isIdle, type Task, type TaskEvent } from "@/api";
import { cx } from "@/lib/cx";
import { cost, count, elapsed } from "@/lib/format";
import { modelLabel } from "@/lib/sidebar-sessions";
import { buildTimeline, summarizeTimeline, type StepKind, type TimelineStep } from "@/lib/timeline";

const ICON: Record<StepKind, LucideIcon> = {
  user: UserIcon,
  tool: WrenchIcon,
  message: MessageSquareIcon,
  thinking: BrainIcon,
  result: FlagIcon,
  error: AlertTriangleIcon,
  model: CpuIcon,
  question: CircleHelpIcon,
  permission: ShieldQuestionIcon,
  delivery: InboxIcon,
  panelFix: WrenchIcon,
  cliTurn: SquareTerminalIcon,
  rewound: RotateCcwIcon,
  terminalOpen: SquareTerminalIcon,
  terminalClosed: SquareTerminalIcon,
  notice: BellIcon,
  background: HourglassIcon,
  cancelled: BanIcon,
  failed: AlertTriangleIcon,
  retry: RefreshCwIcon,
  compacted: FoldVerticalIcon,
  interrupted: PowerOffIcon,
  settings: SlidersHorizontalIcon,
  merged: GitMergeIcon,
  discarded: Trash2Icon,
};

const BAR: Record<StepKind, string> = {
  user: "before:bg-muted-fg/60",
  tool: "before:bg-primary",
  message: "before:bg-completed",
  thinking: "before:bg-queued",
  result: "before:bg-completed",
  error: "before:bg-failed",
  model: "before:bg-muted-fg/60",
  question: "before:bg-queued",
  permission: "before:bg-queued",
  delivery: "before:bg-muted-fg/60",
  panelFix: "before:bg-muted-fg/60",
  cliTurn: "before:bg-muted-fg/60",
  rewound: "before:bg-muted-fg/60",
  terminalOpen: "before:bg-muted-fg/60",
  terminalClosed: "before:bg-muted-fg/60",
  notice: "before:bg-muted-fg/60",
  background: "before:bg-muted-fg/60",
  cancelled: "before:bg-muted-fg/60",
  failed: "before:bg-failed",
  retry: "before:bg-queued",
  compacted: "before:bg-queued",
  interrupted: "before:bg-failed",
  settings: "before:bg-muted-fg/60",
  merged: "before:bg-completed",
  discarded: "before:bg-muted-fg/60",
};

const ROW = "grid grid-cols-[minmax(0,3fr)_4.5rem_6.5rem_minmax(5rem,2fr)] items-center gap-3";

/** Relógio que só anda enquanto a tarefa roda; parada, a linha do tempo não re-renderiza. */
function useClock(running: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);
  return now;
}

export function TaskTimeline({ task, events }: { task: Task; events: TaskEvent[] }) {
  const { t } = useTranslation();
  const running = !isIdle(task.status);
  const now = useClock(running);
  const [toolsOnly, setToolsOnly] = useState(false);
  const uid = useId();
  const origin = task.started_at ? Date.parse(task.started_at) : null;

  const { steps, total } = useMemo(
    () => buildTimeline(events, { origin, running, now, prompt: task.prompt }),
    [events, origin, running, now, task.prompt],
  );
  const summary = useMemo(() => summarizeTimeline(steps, { total }), [steps, total]);
  const shown = toolsOnly ? steps.filter((step) => step.kind === "tool") : steps;
  const label = (step: TimelineStep) => step.name ?? t(`timeline.kind.${step.kind}`);
  // O que depende do idioma ou do nome do modelo; o resto do resumo já vem pronto.
  const detail = (step: TimelineStep) => {
    if (step.models) {
      const [from, to] = [modelLabel(step.models.from), modelLabel(step.models.to)];
      // Ids diferentes com o mesmo nome curto: mostra os ids, senão a troca não diria nada.
      return from === to ? `${step.models.from} → ${step.models.to}` : `${from} → ${to}`;
    }
    if (step.cancelledBy) return t(`timeline.cancelledBy.${step.cancelledBy}`);
    if (step.changes) {
      return step.changes.map(({ setting, from, to }) => {
        const value = (v: string | null) => (v == null ? t("timeline.defaultValue") : setting === "autonomy" ? t(`task.autonomy.${v}`) : v);
        return `${t(setting === "autonomy" ? "task.autonomy" : "effortSelect.label")}: ${value(from)} → ${value(to)}`;
      }).join(" · ");
    }
    if (step.tokens) {
      const { before, after } = step.tokens;
      if (before != null && after != null) return t("timeline.compactedTo", { before, after });
      return before != null ? t("timeline.compactedFrom", { before }) : "";
    }
    const counted = step.attempt ? [step.attempt.number, step.attempt.max].filter((n) => n != null).join("/") : step.kind === "delivery" ? t("timeline.delivered", { count: step.count })
      : step.kind === "rewound" && step.count ? t("timeline.rewoundFiles", { count: step.count }) : "";
    return [counted, step.summary].filter(Boolean).join(" · ");
  };
  const items = shown.map((step) => ({
    value: step.id,
    label: label(step),
    start: step.start,
    duration: step.duration,
  }));
  const busiest = Math.max(1, ...summary.tools.map((tool) => tool.total));

  return (
    <div className="flex flex-col gap-5">
      <dl className="grid grid-cols-2 gap-x-8 gap-y-2 text-sm sm:flex sm:flex-wrap">
        <Stat label={t("timeline.total")} value={elapsed(summary.total)} />
        <Stat label={t("timeline.toolCalls")} value={count(summary.toolCalls)} />
        {summary.slowest && (
          <Stat
            label={t("timeline.slowest")}
            value={t("timeline.slowestValue", {
              name: summary.slowest.name,
              time: elapsed(summary.slowest.duration),
            })}
            detail={summary.slowest.summary}
          />
        )}
      </dl>

      {summary.tools.length > 0 && (
        <section aria-labelledby="timeline-tools" className="flex flex-col gap-2">
          <h3 id="timeline-tools" className="text-muted-fg text-xs font-medium">
            {t("timeline.topTools")}
          </h3>
          <ul className="flex flex-col gap-1.5 text-sm">
            {summary.tools.map((tool) => (
              <li key={tool.name} className="grid grid-cols-[minmax(0,8rem)_minmax(0,1fr)_auto] items-center gap-3">
                <span className="truncate font-mono text-xs" title={tool.name}>{tool.name}</span>
                <span aria-hidden className="bg-muted h-1.5 overflow-hidden rounded-pill">
                  <span
                    className="av-bar bg-primary block h-full rounded-pill"
                    style={{ width: `${(tool.total / busiest) * 100}%` }}
                  />
                </span>
                <span className="text-muted-fg text-xs tabular-nums">
                  {t("timeline.toolUsage", { count: tool.calls, time: elapsed(tool.total) })}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}

      <div className="flex items-center justify-between gap-3">
        <h3 className="text-muted-fg text-xs font-medium">{t("timeline.steps")}</h3>
        <label className="text-muted-fg flex items-center gap-2 text-xs">
          <Switch checked={toolsOnly} onCheckedChange={setToolsOnly}>
            <SwitchThumb />
          </Switch>
          {t("timeline.toolsOnly")}
        </label>
      </div>

      {shown.length === 0 ? (
        <p className="text-muted-fg text-sm">{t(toolsOnly ? "timeline.noTools" : "timeline.empty")}</p>
      ) : (
        <Waterfall
          aria-label={t("timeline.label")}
          items={items}
          range={[0, Math.max(total, 1)]}
          format={elapsed}
          getBarLabel={(_item, details) => t("timeline.barLabel", details)}
          className="flex flex-col text-sm"
        >
          <WaterfallHeaderRow className={cx(ROW, "border-line text-muted-fg border-b pb-1.5 text-xs")}>
            <WaterfallColumnHeader>{t("timeline.column.step")}</WaterfallColumnHeader>
            <WaterfallColumnHeader className="text-end">{t("timeline.column.start")}</WaterfallColumnHeader>
            <WaterfallColumnHeader className="text-end">{t("timeline.column.duration")}</WaterfallColumnHeader>
            <WaterfallColumnHeader>{t("timeline.column.bar")}</WaterfallColumnHeader>
          </WaterfallHeaderRow>
          {shown.map((step) => {
            const Icon = ICON[step.kind];
            const summary = detail(step);
            return (
              <WaterfallRow
                key={step.id}
                value={step.id}
                data-kind={step.kind}
                data-running={step.running || undefined}
                className={cx(ROW, "hover:bg-muted rounded-md py-1 outline-offset-0 data-selected:bg-muted")}
              >
                <WaterfallRowHeader className="flex min-w-0 items-center gap-2">
                  <Icon aria-hidden className={cx("size-3.5 shrink-0", step.isError ? "text-failed" : "text-muted-fg")} />
                  <span className={cx("shrink-0", step.kind === "tool" ? "font-mono text-xs" : "text-xs font-medium")}>
                    {label(step)}
                  </span>
                  {summary && (
                    <span className="text-muted-fg min-w-0 truncate text-xs" title={summary}>
                      {summary}
                    </span>
                  )}
                  {step.kind === "result" && step.costUsd != null && (
                    <span className="text-muted-fg shrink-0 text-xs tabular-nums">{cost(step.costUsd)}</span>
                  )}
                </WaterfallRowHeader>
                <WaterfallCell id={`${uid}-${step.id}-start`} className="text-muted-fg text-end text-xs tabular-nums">
                  {t("timeline.offset", { time: elapsed(step.start) })}
                </WaterfallCell>
                <WaterfallCell id={`${uid}-${step.id}-duration`} className={cx("text-end text-xs tabular-nums", step.running && "text-running")}>
                  {step.running
                    ? t("timeline.inProgress", { time: elapsed(step.duration) })
                    : elapsed(step.duration)}
                </WaterfallCell>
                <WaterfallBar
                  className={cx(
                    "relative h-5 before:absolute before:inset-y-1 before:start-(--waterfall-start)",
                    "before:w-(--waterfall-size) before:min-w-0.5 before:rounded-pill before:content-['']",
                    step.isError ? "before:bg-failed" : BAR[step.kind],
                    step.running && "before:animate-pulse",
                  )}
                />
              </WaterfallRow>
            );
          })}
        </Waterfall>
      )}
    </div>
  );
}

function Stat({ label, value, detail }: { label: string; value: string; detail?: string }) {
  return (
    <div className="min-w-0 sm:max-w-md">
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className="mt-0.5 truncate tabular-nums" title={detail ? `${value} · ${detail}` : value}>
        {value}
        {detail && <span className="text-muted-fg ms-2 font-mono text-xs">{detail}</span>}
      </dd>
    </div>
  );
}
