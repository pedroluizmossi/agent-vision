import { taskRequest } from "@/lib/task-name";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  AlertTriangleIcon,
  BanIcon,
  BellIcon,
  BellRingIcon,
  BrainIcon,
  ChevronRightIcon,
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
  type WaterfallData,
} from "@ui-sdk/react/waterfall";
import { isIdle, type Task, type TaskEvent } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useVisibleRows } from "@/hooks/use-visible-rows";
import { cx } from "@/lib/cx";
import { cost, elapsed, shortTime, timeOfDay } from "@/lib/format";
import { modelLabel } from "@/lib/sidebar-sessions";
import { buildTimeline, summarizeTimeline, timelineAt, type StepKind, type TimelineStep } from "@/lib/timeline";
import { buildTurns, groupQuick, isTimed, longestStep, stripOf, turnsAt, type QuickGroup, type StripKind, type TimelineTurn } from "@/lib/timeline-turns";
import { Disclosure } from "@/components/Disclosure";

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
  watched: BellRingIcon,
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

/** Cores da faixa do turno e da legenda; o fundo da faixa é o modelo. */
const STRIP: Record<StripKind, string> = {
  tool: "var(--ui-primary)",
  error: "var(--failed)",
  compacted: "var(--cancelled)",
  waiting: "var(--blocked)",
};
const STRIP_KINDS = Object.keys(STRIP) as StripKind[];

const ROW = "grid grid-cols-[minmax(0,1fr)_minmax(4rem,7.5rem)_4.75rem] items-center gap-x-2.5";
/** Altura das linhas, em px: é ela que diz quais estão à vista. */
const TURN_HEIGHT = 72;
const STEP_HEIGHT = 28;
/** A posição no tempo está na faixa do turno, não na coluna do `Waterfall`: um eixo fixo não refaz as linhas a cada segundo. */
const RANGE: [number, number] = [0, 1];

type Row =
  | { kind: "turn"; id: string; turn: TimelineTurn }
  | { kind: "group"; id: string; group: QuickGroup; longest: number }
  | { kind: "step"; id: string; step: TimelineStep; longest: number; nested: boolean };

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
  const [grouped, setGrouped] = usePersistentState("av.timelineGroup", false);
  const started = task.started_at ? Date.parse(task.started_at) : null;

  // Montar custa o histórico inteiro: só quando chega evento. O relógio mexe apenas no que está em andamento.
  const base = useMemo(() => {
    const timeline = buildTimeline(events, { origin: started, running, now: started ?? Date.now(), prompt: taskRequest(task) });
    return { timeline, turns: buildTurns(events, timeline, { running, prompt: taskRequest(task) }) };
  }, [events, started, running, task.prompt]);
  const { origin } = base.timeline;
  const { steps, total } = useMemo(() => (running ? timelineAt(base.timeline, now) : base.timeline), [base, running, now]);
  const turns = useMemo(() => (running ? turnsAt(base.turns, total) : base.turns), [base, running, total]);
  const summary = useMemo(() => summarizeTimeline(steps, { total }), [steps, total]);
  const kinds = useMemo(() => new Set(base.turns.flatMap((turn) => stripOf(turn).map((part) => part.kind))), [base]);

  // Só o último turno começa aberto; o que a pessoa abre ou fecha vale até ela sair da conversa.
  const [chosen, setChosen] = useState<ReadonlyMap<string, boolean>>(new Map());
  const lastTurn = base.turns.at(-1)?.id;
  const isOpen = (id: string) => chosen.get(id) ?? id === lastTurn;
  const expand = useCallback((id: string, open: boolean) => setChosen((old) => new Map(old).set(id, open)), []);

  const items: WaterfallData = [];
  const expanded: string[] = [];
  const rows: Row[] = [];
  const tops = [0];
  const push = (row: Row) => {
    rows.push(row);
    tops.push(tops.at(-1)! + (row.kind === "turn" ? TURN_HEIGHT : STEP_HEIGHT));
  };
  for (const turn of turns) {
    const shown = toolsOnly ? turn.steps.filter((step) => step.kind === "tool") : turn.steps;
    if (toolsOnly && shown.length === 0) continue;
    const longest = longestStep(turn);
    const open = isOpen(turn.id);
    push({ kind: "turn", id: turn.id, turn });
    if (open) expanded.push(turn.id);
    const children = (grouped ? groupQuick(shown) : shown).map((node) => {
      if (!("steps" in node)) {
        if (open) push({ kind: "step", id: node.id, step: node, longest, nested: false });
        return stepItem(node, t);
      }
      const inside = isOpen(node.id);
      if (inside) expanded.push(node.id);
      if (open) {
        push({ kind: "group", id: node.id, group: node, longest });
        if (inside) for (const step of node.steps) push({ kind: "step", id: step.id, step, longest, nested: true });
      }
      return {
        value: node.id, label: t("timeline.quick", { count: node.steps.length }), start: node.steps[0]!.start, duration: node.duration,
        children: node.steps.map((step) => stepItem(step, t)),
      };
    });
    items.push({ value: turn.id, label: turnTitle(turn, t), start: turn.start, duration: turn.duration, ...(children.length ? { children } : {}) });
  }

  const { list, start, end, reveal } = useVisibleRows(tops);
  // A linha com o foco continua montada fora da vista, senão rolar a tela o perderia.
  const [focused, setFocused] = useState<string | null>(null);
  const mounted = rows.slice(start, end).map((row, i) => ({ row, index: start + i }));
  const kept = focused === null ? -1 : rows.findIndex((row) => row.id === focused);
  if (kept >= 0 && kept < start) mounted.unshift({ row: rows[kept]!, index: kept });
  else if (kept >= end) mounted.push({ row: rows[kept]!, index: kept });

  // Abre no último turno, que é o que interessa; depois disso, quem manda na rolagem é a pessoa.
  const placed = useRef(false);
  const lastIndex = rows.findLastIndex((row) => row.kind === "turn");
  useLayoutEffect(() => {
    if (placed.current || lastIndex < 0) return;
    placed.current = true;
    if (lastIndex > 0) reveal(lastIndex, true);
  }, [lastIndex, reveal]);

  const barLabel = useCallback((_item: unknown, details: { start: string; duration: string }) => t("timeline.barLabel", details), [t]);
  const busiest = Math.max(1, ...summary.tools.map((tool) => tool.total));

  return (
    <div className="flex flex-col gap-3">
      <div className="text-muted-fg flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
        <span className="tabular-nums">
          <span className="text-fg font-medium">{t("timeline.working", { time: elapsed(turns.reduce((sum, turn) => sum + turn.duration, 0)) })}</span>
          {" · "}{t("timeline.elapsed", { time: elapsed(total) })}
        </span>
        <ul className="flex flex-wrap gap-x-3">
          {STRIP_KINDS.filter((kind) => kinds.has(kind)).map((kind) => <Legend key={kind} color={STRIP[kind]} label={t(`timeline.legend.${kind}`)} />)}
          <Legend label={t("timeline.legend.model")} />
        </ul>
      </div>

      {summary.tools.length > 0 && (
        <Disclosure className="text-sm" triggerClassName="text-muted-fg hover:text-fg p-0 text-xs font-normal"
          summary={`${t("timeline.topTools")} · ${t("timeline.callCount", { count: summary.toolCalls })}`}>
          <ul aria-label={t("timeline.topTools")} className="mt-2 flex flex-col gap-1.5">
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
          {summary.slowest && (
            <p className="text-muted-fg mt-2 truncate text-xs" title={summary.slowest.summary}>
              {t("timeline.slowest")}: {t("timeline.slowestValue", { name: summary.slowest.name, time: elapsed(summary.slowest.duration) })}
              <span className="ms-2 font-mono">{summary.slowest.summary}</span>
            </p>
          )}
        </Disclosure>
      )}

      <div className="text-muted-fg flex flex-wrap items-center gap-x-5 gap-y-1 text-xs">
        <label className="flex items-center gap-2">
          <Switch checked={toolsOnly} onCheckedChange={setToolsOnly}><SwitchThumb /></Switch>
          {t("timeline.toolsOnly")}
        </label>
        <label className="flex items-center gap-2">
          <Switch checked={grouped} onCheckedChange={setGrouped}><SwitchThumb /></Switch>
          {t("timeline.groupQuick")}
        </label>
      </div>

      {rows.length === 0 ? (
        <p className="text-muted-fg text-sm">{t(toolsOnly ? "timeline.noTools" : "timeline.empty")}</p>
      ) : (
        <Waterfall
          aria-label={t("timeline.label")}
          aria-rowcount={rows.length + 1}
          items={items}
          expanded={expanded}
          onExpandedChange={(next) => {
            for (const id of next) if (!expanded.includes(id)) expand(id, true);
            for (const id of expanded) if (!next.includes(id)) expand(id, false);
          }}
          onHighlight={(value, { index }) => {
            setFocused(value);
            reveal(index);
          }}
          range={RANGE}
          format={elapsed}
          getBarLabel={barLabel}
          className="text-sm"
        >
          <WaterfallHeaderRow className="sr-only">
            <WaterfallColumnHeader>{t("timeline.column.step")}</WaterfallColumnHeader>
            <WaterfallColumnHeader>{t("timeline.column.bar")}</WaterfallColumnHeader>
            <WaterfallColumnHeader>{t("timeline.column.duration")}</WaterfallColumnHeader>
          </WaterfallHeaderRow>
          <div ref={list} role="rowgroup" className="relative" style={{ height: tops.at(-1) }}>
            {mounted.map(({ row, index }) => {
              const place = { index, top: tops[index]!, onFocus: setFocused };
              if (row.kind === "turn") return <TurnRow key={row.id} turn={row.turn} origin={origin} open={isOpen(row.id)} onOpen={expand} {...place} />;
              if (row.kind === "group") return <GroupRow key={row.id} group={row.group} longest={row.longest} open={isOpen(row.id)} onOpen={expand} {...place} />;
              return <StepRow key={row.id} step={row.step} origin={origin} longest={row.longest} nested={row.nested} {...place} />;
            })}
          </div>
        </Waterfall>
      )}
    </div>
  );
}

const stepItem = (step: TimelineStep, t: TFunction) => ({
  value: step.id, label: stepLabel(step, t), start: step.start, duration: isTimed(step) ? step.duration : 0,
});

const turnTitle = (turn: TimelineTurn, t: TFunction) =>
  turn.kind === "user" ? turn.text : turn.text ? t("timeline.agentBackWith", { text: turn.text }) : t("timeline.agentBack");

function Legend({ color, label }: { color?: string; label: string }) {
  return (
    <li className="flex items-center gap-1.5">
      <span aria-hidden className={cx("size-2 rounded-xs", !color && "bg-muted-fg/40")} style={color ? { background: color } : undefined} />
      {label}
    </li>
  );
}

const stepLabel = (step: TimelineStep, t: TFunction) => step.name ?? t(`timeline.kind.${step.mergedPull ? "closed" : step.kind}`);

/** O que depende do idioma ou do nome do modelo; o resto do resumo já vem pronto. */
function stepDetail(step: TimelineStep, t: TFunction): string {
  if (step.models) {
    const [from, to] = [modelLabel(step.models.from), modelLabel(step.models.to)];
    // Ids diferentes com o mesmo nome curto: mostra os ids, senão a troca não diria nada.
    return from === to ? `${step.models.from} → ${step.models.to}` : `${from} → ${to}`;
  }
  if (step.mergedPull) return t("timeline.mergedBy", { number: step.mergedPull });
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

interface Place {
  index: number;
  top: number;
  onFocus: (id: string) => void;
}

/** Abre e fecha com o clique na linha inteira, ou com Enter e espaço; as setas são do `Waterfall`. */
function opens(id: string, open: boolean, onOpen: (id: string, open: boolean) => void) {
  return {
    onClick: () => onOpen(id, !open),
    onKeyDown: (event: KeyboardEvent) => {
      if ((event.key !== "Enter" && event.key !== " ") || event.repeat) return;
      event.preventDefault();
      onOpen(id, !open);
    },
  };
}

const Chevron = ({ open }: { open: boolean }) => (
  <ChevronRightIcon aria-hidden className={cx("text-muted-fg size-3.5 shrink-0", open && "rotate-90")} />
);

/** Um turno: o pedido, quanto durou, quanto custou e em que o tempo foi gasto. */
const TurnRow = memo(function TurnRow({ turn, origin, open, onOpen, index, top, onFocus }: Place & {
  turn: TimelineTurn;
  origin: number;
  open: boolean;
  onOpen: (id: string, open: boolean) => void;
}) {
  const { t } = useTranslation();
  const title = turnTitle(turn, t);
  const strip = useMemo(() => {
    const stops = stripOf(turn).flatMap(({ kind, from, to }) => [
      `transparent ${from * 100}%`, `${STRIP[kind]} ${from * 100}%`, `${STRIP[kind]} ${to * 100}%`, `transparent ${to * 100}%`,
    ]);
    return stops.length ? `linear-gradient(to right, ${stops.join(", ")})` : undefined;
  }, [turn]);
  return (
    <WaterfallRow
      aria-rowindex={index + 2}
      value={turn.id}
      data-kind="turn"
      data-running={turn.running || undefined}
      className="border-line hover:bg-muted absolute inset-x-0 grid cursor-pointer grid-cols-[minmax(0,1fr)_auto] content-center gap-x-2.5 gap-y-1.5 border-t px-1 outline-offset-0"
      style={{ top, height: TURN_HEIGHT }}
      onFocus={() => onFocus(turn.id)}
      {...opens(turn.id, open, onOpen)}
    >
      <WaterfallRowHeader className="flex min-w-0 items-center gap-1.5">
        <Chevron open={open} />
        <span title={title} className={cx("truncate text-sm", turn.kind === "user" ? "font-medium" : "text-muted-fg italic")}>{title}</span>
      </WaterfallRowHeader>
      <WaterfallCell id={`${turn.id}-duration`} className={cx("text-end text-sm font-medium tabular-nums", turn.running && "text-running")}>
        {elapsed(turn.duration)}
      </WaterfallCell>
      <WaterfallBar className="bg-muted-fg/30 col-span-2 ms-5 h-2.5 rounded-xs rtl:-scale-x-100" style={{ backgroundImage: strip }} />
      <WaterfallCell id={`${turn.id}-info`} className="text-muted-fg col-span-2 ms-5 flex gap-3 text-xs tabular-nums">
        <span>{shortTime(new Date(origin + turn.start).toISOString())}</span>
        <span>{t("timeline.turnSteps", { count: turn.steps.length })}</span>
        {turn.errors > 0 && <span className="text-failed">{t("timeline.turnErrors", { count: turn.errors })}</span>}
        {turn.costUsd > 0 && <span className="ms-auto">{cost(turn.costUsd)}</span>}
      </WaterfallCell>
    </WaterfallRow>
  );
});

/** A barra compara a duração com a do passo mais longo do turno. */
function Bar({ size, className }: { size: number; className: string }) {
  return (
    <WaterfallBar className="h-2.5">
      <span aria-hidden className={cx("block h-full min-w-px rounded-xs", className)} style={{ width: `${Math.min(1, size) * 100}%` }} />
    </WaterfallBar>
  );
}

const STEP_ROW = cx(ROW, "hover:bg-muted data-selected:bg-muted absolute inset-x-0 h-7 rounded-sm pe-1 outline-offset-0");

const GroupRow = memo(function GroupRow({ group, longest, open, onOpen, index, top, onFocus }: Place & {
  group: QuickGroup;
  longest: number;
  open: boolean;
  onOpen: (id: string, open: boolean) => void;
}) {
  const { t } = useTranslation();
  const names = new Map<string, number>();
  for (const step of group.steps) names.set(step.name ?? "", (names.get(step.name ?? "") ?? 0) + 1);
  return (
    <WaterfallRow aria-rowindex={index + 2} value={group.id} data-kind="group" className={cx(STEP_ROW, "cursor-pointer ps-6")} style={{ top }}
      onFocus={() => onFocus(group.id)} {...opens(group.id, open, onOpen)}>
      <WaterfallRowHeader className="flex min-w-0 items-center gap-2 text-xs">
        <Chevron open={open} />
        <span className="shrink-0 font-medium">{t("timeline.quick", { count: group.steps.length })}</span>
        <span className="text-muted-fg min-w-0 truncate font-mono">{[...names].map(([name, calls]) => `${name} ${calls}`).join(", ")}</span>
      </WaterfallRowHeader>
      <Bar size={group.duration / longest} className="bg-primary" />
      <WaterfallCell id={`${group.id}-duration`} className="text-muted-fg text-end text-xs tabular-nums">{elapsed(group.duration)}</WaterfallCell>
    </WaterfallRow>
  );
});

/** Um passo: com o relógio andando, só as linhas que mudaram são refeitas. */
const StepRow = memo(function StepRow({ step, origin, longest, nested, index, top, onFocus }: Place & {
  step: TimelineStep;
  origin: number;
  longest: number;
  nested: boolean;
}) {
  const { t } = useTranslation();
  const Icon = ICON[step.kind];
  const summary = stepDetail(step, t);
  const timed = isTimed(step);
  // O passo que pesa no turno, para o olho achar sem ler os números.
  const heavy = timed && step.duration >= 1000 && step.duration > longest / 4;
  return (
    <WaterfallRow
      aria-rowindex={index + 2}
      value={step.id}
      data-kind={step.kind}
      data-running={step.running || undefined}
      title={t("timeline.startedAt", { time: timeOfDay(new Date(origin + step.start).toISOString()) })}
      className={cx(STEP_ROW, nested ? "ps-11" : "ps-6")}
      style={{ top }}
      onFocus={() => onFocus(step.id)}
    >
      <WaterfallRowHeader className="flex min-w-0 items-center gap-2">
        <Icon aria-hidden className={cx("size-3.5 shrink-0", step.isError ? "text-failed" : "text-muted-fg")} />
        <span className={cx("shrink-0", step.kind === "tool" ? "max-w-[calc(100%-1.875rem)] truncate font-mono text-xs" : "text-xs font-medium")}>
          {stepLabel(step, t)}
        </span>
        {summary && <span className="text-muted-fg min-w-0 truncate text-xs" title={summary}>{summary}</span>}
        {step.kind === "result" && step.costUsd != null && (
          <span className="text-muted-fg shrink-0 text-xs tabular-nums">{cost(step.costUsd)}</span>
        )}
      </WaterfallRowHeader>
      {timed ? (
        <Bar size={step.queued ? 0 : step.duration / longest} className={cx(
          step.isError ? "bg-failed" : step.kind === "tool" ? "bg-primary" : step.kind === "compacted" ? "bg-cancelled" : step.kind === "retry" ? "bg-queued"
            : step.kind === "background" ? "bg-muted-fg/60" : "bg-blocked",
          step.running && !step.queued && "animate-pulse",
        )} />
      ) : <WaterfallBar />}
      <WaterfallCell id={`${step.id}-duration`} className={cx("truncate text-end text-xs tabular-nums",
        step.queued ? "text-muted-fg" : step.running && timed ? "text-running" : heavy ? "font-semibold" : "text-muted-fg")}>
        {!timed ? null : step.queued ? (
          <span title={t("timeline.queuedHint", { time: elapsed(step.duration) })}>{t("timeline.queued")}</span>
        ) : step.running ? (
          // Em andamento, a cor diz o estado: o texto inteiro quebraria a linha, que tem altura fixa.
          <span title={t("timeline.inProgress", { time: elapsed(step.duration) })}>
            <span className="sr-only">{t("timeline.inProgress", { time: "" })}</span>
            {elapsed(step.duration)}
          </span>
        ) : elapsed(step.duration)}
      </WaterfallCell>
    </WaterfallRow>
  );
});
