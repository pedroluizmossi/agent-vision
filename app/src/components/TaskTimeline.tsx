import { memo, useCallback, useEffect, useId, useMemo, useState } from "react";
import type { TFunction } from "i18next";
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
import { useVisibleRows } from "@/hooks/use-visible-rows";
import { cx } from "@/lib/cx";
import { cost, count, elapsed } from "@/lib/format";
import { modelLabel } from "@/lib/sidebar-sessions";
import { buildTimeline, summarizeTimeline, timelineAt, type StepKind, type TimelineStep } from "@/lib/timeline";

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
/** Altura de toda linha, em px (`h-7`): é ela que diz quais linhas estão à vista. */
const ROW_HEIGHT = 28;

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

  // Montar custa o histórico inteiro: só quando chega evento. O relógio mexe apenas nos passos em andamento.
  const base = useMemo(
    () => buildTimeline(events, { origin, running, now: origin ?? Date.now(), prompt: task.prompt }),
    [events, origin, running, task.prompt],
  );
  const { steps, total } = useMemo(() => (running ? timelineAt(base, now) : base), [base, running, now]);
  const summary = useMemo(() => summarizeTimeline(steps, { total }), [steps, total]);
  const shown = useMemo(() => (toolsOnly ? steps.filter((step) => step.kind === "tool") : steps), [steps, toolsOnly]);
  const items = useMemo(
    () => shown.map((step) => ({ value: step.id, label: stepLabel(step, t), start: step.start, duration: step.duration })),
    [shown, t],
  );
  const { list, start, end, reveal } = useVisibleRows(shown.length, ROW_HEIGHT);
  // A linha com o foco continua montada fora da vista, senão rolar a tela o perderia.
  const [focused, setFocused] = useState<string | null>(null);
  const rows = shown.slice(start, end).map((step, i) => ({ step, index: start + i }));
  const kept = focused === null ? -1 : shown.findIndex((step) => step.id === focused);
  if (kept >= 0 && kept < start) rows.unshift({ step: shown[kept]!, index: kept });
  else if (kept >= end) rows.push({ step: shown[kept]!, index: kept });
  const barLabel = useCallback((_item: unknown, details: { start: string; duration: string }) => t("timeline.barLabel", details), [t]);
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
          aria-rowcount={shown.length + 1}
          items={items}
          onHighlight={(value, { index }) => {
            setFocused(value);
            reveal(index);
          }}
          range={[0, Math.max(total, 1)]}
          format={elapsed}
          getBarLabel={barLabel}
          className="flex flex-col text-sm"
        >
          <WaterfallHeaderRow className={cx(ROW, "border-line text-muted-fg border-b pb-1.5 text-xs")}>
            <WaterfallColumnHeader>{t("timeline.column.step")}</WaterfallColumnHeader>
            <WaterfallColumnHeader className="text-end">{t("timeline.column.start")}</WaterfallColumnHeader>
            <WaterfallColumnHeader className="text-end">{t("timeline.column.duration")}</WaterfallColumnHeader>
            <WaterfallColumnHeader>{t("timeline.column.bar")}</WaterfallColumnHeader>
          </WaterfallHeaderRow>
          <div ref={list} role="rowgroup" className="relative" style={{ height: shown.length * ROW_HEIGHT }}>
            {rows.map(({ step, index }) => <StepRow key={step.id} step={step} index={index} uid={uid} onFocus={setFocused} />)}
          </div>
        </Waterfall>
      )}
    </div>
  );
}

const stepLabel = (step: TimelineStep, t: TFunction) => step.name ?? t(`timeline.kind.${step.kind}`);

/** O que depende do idioma ou do nome do modelo; o resto do resumo já vem pronto. */
function stepDetail(step: TimelineStep, t: TFunction): string {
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
}

/** Uma linha: com o relógio andando, só as que mudaram são refeitas. */
const StepRow = memo(function StepRow({ step, index, uid, onFocus }: {
  step: TimelineStep;
  index: number;
  uid: string;
  onFocus: (id: string) => void;
}) {
  const { t } = useTranslation();
  const Icon = ICON[step.kind];
  const summary = stepDetail(step, t);
  return (
    <WaterfallRow
      aria-rowindex={index + 2}
      value={step.id}
      data-kind={step.kind}
      data-running={step.running || undefined}
      className={cx(ROW, "hover:bg-muted absolute inset-x-0 h-7 rounded-md outline-offset-0 data-selected:bg-muted")}
      style={{ top: index * ROW_HEIGHT }}
      onFocus={() => onFocus(step.id)}
    >
      <WaterfallRowHeader className="flex min-w-0 items-center gap-2">
        <Icon aria-hidden className={cx("size-3.5 shrink-0", step.isError ? "text-failed" : "text-muted-fg")} />
        <span className={cx("shrink-0", step.kind === "tool" ? "max-w-[calc(100%-1.875rem)] truncate font-mono text-xs" : "text-xs font-medium")}>
          {stepLabel(step, t)}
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
      <WaterfallCell id={`${uid}-${step.id}-duration`} className={cx("truncate text-end text-xs tabular-nums", step.queued ? "text-muted-fg" : step.running && "text-running")}>
        {step.queued ? (
          <span title={t("timeline.queuedHint", { time: elapsed(step.duration) })}>{t("timeline.queued")}</span>
        ) : step.running ? (
          // Em andamento, a cor diz o estado: o texto inteiro quebraria a linha, que tem altura fixa.
          <span title={t("timeline.inProgress", { time: elapsed(step.duration) })}>
            <span className="sr-only">{t("timeline.inProgress", { time: "" })}</span>
            {elapsed(step.duration)}
          </span>
        ) : elapsed(step.duration)}
      </WaterfallCell>
      <WaterfallBar
        className={cx(
          "relative h-5 before:absolute before:inset-y-1 before:start-(--waterfall-start)",
          "before:w-(--waterfall-size) before:min-w-0.5 before:rounded-pill before:content-['']",
          step.isError ? "before:bg-failed" : step.queued ? "before:bg-queued" : BAR[step.kind],
          step.running && !step.queued && "before:animate-pulse",
        )}
      />
    </WaterfallRow>
  );
});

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
