// O contexto por turno no painel Detalhes: uma linha de largura fixa, com um turno ou com centenas. A da tela Uso (`UsageContextDetail`)
// compara tarefas e cabe mais largura; as regras e os textos são os mesmos.
import { memo, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { ArchiveIcon } from "lucide-react";
import type { ContextTurn } from "@/api";
import { cx } from "@/lib/cx";
import { biggestJumps, compactionMarks, contextLines, contextScale, roundTicks, turnSlots } from "@/lib/usage-context";
import { compact, compactChange } from "@/lib/usage-format";
import { TurnFigures, turnText, useTurnCursor } from "./ContextTurns";

type Slots = (ContextTurn | null)[];

/** Menos turnos medidos que isto cabem numa frase. */
const CHART_FROM = 3;

/** `dot`: a cor do último turno, a mesma da barra. Só redesenha com turnos novos: a conversa muda a cada evento. */
export const ConversationContextChart = memo(function ConversationContextChart({ turns, dot }: { turns: ContextTurn[]; dot: string }) {
  const { t } = useTranslation();
  const measured = turns.filter((turn) => turn.end != null || turn.compactions.length > 0);
  const last = turns.at(-1);
  if (!last || !measured.length) return null;
  const chart = measured.length >= CHART_FROM;
  const jumps = chart ? biggestJumps(turns) : [];
  return (
    <section aria-labelledby="context-per-turn" className="flex min-w-0 flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <h4 id="context-per-turn" className="text-fg text-xs font-semibold">{t("usage.context.chart")}</h4>
        {chart && last.growth != null && <span className="text-muted-fg text-xs tabular-nums">{t("task.context.last", { change: compactChange(last.growth) })}</span>}
      </div>
      {chart ? <Chart turns={turns} jumps={jumps} dot={dot} /> : <p className="text-muted-fg text-xs">{fewTurns(turns, t)}</p>}
      <Compactions turns={turns} />
      {jumps.length > 0 && (
        <div className="flex flex-col gap-1 text-xs">
          <p id="context-jumps" className="text-muted-fg">{t("task.context.jumps", { count: jumps.length })}</p>
          <ul aria-labelledby="context-jumps" className="flex flex-col gap-1">
            {jumps.map((turn) => (
              <li key={turn.turn} className="flex items-center gap-2">
                <span aria-hidden className="bg-fg size-1.5 shrink-0 rounded-pill" />
                {t("usage.context.turn", { turn: turn.turn })}
                <span className="ms-auto tabular-nums">{compactChange(turn.growth!)}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
});

function fewTurns(turns: ContextTurn[], t: TFunction): string {
  const last = turns.at(-1)!;
  const before = turns.at(-2)?.end;
  return turns.length === 2 && last.growth != null && last.end != null && before != null
    ? t("task.context.fromTo", { turn: last.turn, from: compact(before), to: compact(last.end) })
    : t("task.context.fewTurns", { count: turns.length });
}

function Compactions({ turns }: { turns: ContextTurn[] }) {
  const { t } = useTranslation();
  const count = turns.reduce((sum, turn) => sum + turn.compactions.length, 0);
  const turn = turns.findLast((other) => other.compactions.length > 0);
  if (!turn) return null;
  const { before, after } = turn.compactions.at(-1)!;
  const sizes = before != null && after != null;
  return (
    <p className="text-muted-fg flex gap-2 text-xs">
      <ArchiveIcon aria-hidden className="mt-0.5 size-3 shrink-0" />
      {t(`task.context.${sizes ? "compacted" : "compactedOnly"}`, { count, turn: turn.turn, before: compact(before ?? 0), after: compact(after ?? 0) })}
    </p>
  );
}

function Chart({ turns, jumps, dot }: { turns: ContextTurn[]; jumps: ContextTurn[]; dot: string }) {
  const { t } = useTranslation();
  const slots = useMemo(() => turnSlots(turns), [turns]);
  const scale = useMemo(() => contextScale(turns), [turns]);
  const first = turns[0]!.turn;
  const last = slots.length - 1;
  // Pelo número do turno, para a escolha não andar quando chega outro. Sem escolha, vale o último.
  const [picked, setPicked] = useState<number | null>(null);
  const index = picked != null && picked >= first && picked - first <= last ? picked - first : last;
  const { hover, handlers } = useTurnCursor(slots.length, index, (i) => setPicked(first + i));
  // O foco do teclado mostra a dica do turno escolhido; o do clique não a deixa presa na tela.
  const [keyboard, setKeyboard] = useState(false);
  const shown = hover ?? (keyboard ? index : null);
  const place = (i: number) => `${((i + 0.5) / slots.length) * 100}%`;
  const height = (value: number) => `${(value / scale.max) * 100}%`;
  const missing = (i: number) => `${t("usage.context.turn", { turn: first + i })}. ${t("task.context.noMeasure")}`;
  const end = slots[last]?.end;
  return (
    <div className="flex flex-col gap-1">
      {/* O controle cobre o rótulo de cima e a faixa de baixo: o mouse lê um turno em qualquer altura. */}
      <div role="slider" tabIndex={0} aria-label={t("usage.context.chart")} aria-orientation="horizontal"
        aria-valuemin={first} aria-valuemax={first + last} aria-valuenow={first + index}
        aria-valuetext={slots[index] ? turnText(slots[index], t) : missing(index)}
        {...handlers}
        onKeyDown={(event) => { setKeyboard(true); handlers.onKeyDown(event); }}
        onClick={(event) => { setKeyboard(false); handlers.onClick(event); }}
        onFocus={() => setKeyboard(true)} onBlur={() => setKeyboard(false)}
        className="focus-visible:outline-primary relative cursor-crosshair pt-4 focus-visible:outline-2 focus-visible:outline-offset-2">
        <div className="relative h-20">
          <Plot slots={slots} jumps={jumps} max={scale.max} />
          {scale.inView && (
            <span aria-hidden className="border-muted-fg pointer-events-none absolute inset-x-0 border-t border-dashed" style={{ bottom: height(scale.cap!.tokens) }}>
              <span className="text-muted-fg absolute bottom-0 left-0 text-[10px] leading-4 tabular-nums">{t(`task.context.cap.${scale.cap!.kind}`, { total: compact(scale.cap!.tokens) })}</span>
            </span>
          )}
          {end != null && (
            <span aria-hidden data-last className={cx("pointer-events-none absolute size-2 -translate-x-1/2 translate-y-1/2 rounded-pill", dot)}
              style={{ left: place(last), bottom: height(end) }} />
          )}
          {shown != null && (
            <span aria-hidden data-cursor className="bg-fg pointer-events-none absolute inset-y-0 w-px -translate-x-1/2" style={{ left: place(shown) }}>
              {slots[shown]?.end != null && (
                <span className="bg-fg absolute left-1/2 size-2 -translate-x-1/2 translate-y-1/2 rounded-pill" style={{ bottom: height(slots[shown].end) }} />
              )}
            </span>
          )}
        </div>
        <Marks slots={slots} />
        {shown != null && (
          <Tip place={((shown + 0.5) / slots.length) * 100}>
            <p className="mb-1 font-medium">{t("usage.context.turn", { turn: first + shown })}</p>
            {slots[shown] ? <TurnFigures turn={slots[shown]} /> : <p className="text-muted-fg">{t("task.context.noMeasure")}</p>}
          </Tip>
        )}
      </div>
      <Axis first={first} last={first + last} />
      {scale.cap && !scale.inView && (
        <p className="text-muted-fg text-xs">{t(`usage.context.capAbove.${scale.cap.kind}`, { total: compact(scale.cap.tokens) })}</p>
      )}
    </div>
  );
}

/** A dica fica acima do gráfico; sem espaço na parte à vista do painel, desce para baixo dele. */
function Tip({ place, children }: { place: number; children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [below, setBelow] = useState(false);
  useLayoutEffect(() => {
    const tip = ref.current!;
    const chart = tip.parentElement!.getBoundingClientRect();
    let view = tip.parentElement;
    while (view && !/auto|scroll|hidden/.test(getComputedStyle(view).overflowY)) view = view.parentElement;
    setBelow(!!view && chart.top - tip.getBoundingClientRect().height < view.getBoundingClientRect().top);
  }, []);
  return (
    <div ref={ref} role="tooltip" className={cx("bg-bg border-line text-fg pointer-events-none absolute z-20 w-max max-w-[90%] min-w-40 rounded-md border px-3 py-2 text-xs shadow-md", below ? "top-full" : "bottom-full")}
      style={{ left: `${place}%`, transform: `translateX(-${place}%)` }}>
      {children}
    </div>
  );
}

/** A linha, a área, as quedas e os saltos. À parte do cursor, para passar o mouse num gráfico longo não o redesenhar. */
const Plot = memo(function Plot({ slots, jumps, max }: { slots: Slots; jumps: ContextTurn[]; max: number }) {
  const { lines, drops } = useMemo(() => contextLines(slots), [slots]);
  const first = slots[0]!.turn;
  const x = (at: number) => ((at + 0.5) / slots.length) * 100;
  const y = (tokens: number) => 100 - (tokens / max) * 100;
  const line = (points: { at: number; tokens: number }[]) => points.map(({ at, tokens }, i) => `${i ? "L" : "M"}${x(at)} ${y(tokens)}`).join("");
  const long = lines.filter((points) => points.length > 1);
  const stroke = { fill: "none", stroke: "currentColor", vectorEffect: "non-scaling-stroke" } as const;
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0">
      <span className="border-line absolute inset-x-0 bottom-0 border-t" />
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="text-muted-fg absolute inset-0 size-full overflow-visible">
        <path data-area d={long.map((points) => `${line(points)}L${x(points.at(-1)!.at)} 100L${x(points[0]!.at)} 100Z`).join("")} fill="currentColor" opacity={0.25} />
        <path data-line d={long.map(line).join("")} {...stroke} strokeWidth={1.5} />
        <path data-drops d={drops.map(({ at, from, to }) => `M${x(at)} ${y(from)}L${x(at)} ${y(to)}`).join("")} {...stroke} strokeWidth={1} strokeDasharray="3 2" />
        <path data-jumps className="text-fg" d={jumps.map(({ turn, end, growth }) =>
          `M${x(turn - first - 1)} ${y(end! - growth!)}L${x(turn - first)} ${y(end!)}`).join("")} {...stroke} strokeWidth={2.5} />
      </svg>
      {/* Um turno entre duas interrupções não tem linha: sem o ponto, sumiria. */}
      {lines.flatMap((points) => (points.length === 1 ? points : [])).map(({ at, tokens }) => (
        <span key={at} data-single className="bg-muted-fg absolute size-1 -translate-x-1/2 translate-y-1/2 rounded-pill" style={{ left: `${x(at)}%`, bottom: `${100 - y(tokens)}%` }} />
      ))}
      {jumps.map(({ turn, end }) => (
        <span key={turn} className="bg-fg absolute size-1.5 -translate-x-1/2 translate-y-1/2 rounded-pill" style={{ left: `${x(turn - first)}%`, bottom: `${100 - y(end!)}%` }} />
      ))}
    </div>
  );
});

/** A faixa das compactações: as que se encostariam viram uma marca só. */
const Marks = memo(function Marks({ slots }: { slots: Slots }) {
  return (
    <div aria-hidden className="relative h-3">
      {compactionMarks(slots).map(({ from, to }) => (
        <span key={from} data-compaction className="bg-muted-fg absolute top-1 h-1.5 min-w-[3px] -translate-x-1/2"
          style={{ left: `${((from + to + 1) / 2 / slots.length) * 100}%`, width: `${((to - from) / slots.length) * 100}%` }} />
      ))}
    </div>
  );
});

function Axis({ first, last }: { first: number; last: number }) {
  const { t } = useTranslation();
  return (
    <div aria-hidden className="text-muted-fg relative flex h-3.5 justify-between text-[10px] leading-3.5 tabular-nums">
      <span>{t("usage.context.turn", { turn: first })}</span>
      {roundTicks(first, last).map((turn) => (
        <span key={turn} className="absolute -translate-x-1/2" style={{ left: `${((turn - first + 0.5) / (last - first + 1)) * 100}%` }}>{turn}</span>
      ))}
      <span>{last}</span>
    </div>
  );
}
