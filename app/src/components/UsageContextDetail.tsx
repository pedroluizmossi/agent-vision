// Os turnos de uma tarefa no bloco Contexto: o gráfico, o turno escolhido com a composição dele e a tabela.
import { memo, useMemo, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { ArchiveIcon } from "lucide-react";
import { AGENT_LABEL, type ContextTask, type ContextTurn } from "@/api";
import { useChartColors } from "@/hooks/use-chart-colors";
import { useAgentFeature, useContextTurns } from "@/lib/daemon";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { count, dateTime, percent } from "@/lib/format";
import { contextScale, contextShares, joinsPrevious, turnTicks, type ContextShare } from "@/lib/usage-context";
import { compact, compactChange } from "@/lib/usage-format";
import { Disclosure } from "./Disclosure";

/** Itens mostrados de cada grupo da composição. */
const ITEMS = 10;
/** Com mais turnos que isto, os pontos do fim se encostam: só os soltos e o escolhido ganham um. */
const DOTS = 120;

const tokens = (value: number | null) => (value == null ? "—" : count(value));

const peakText = (turn: ContextTurn, t: TFunction) =>
  turn.reconstructed && turn.peak != null ? t("usage.context.atLeast", { value: count(turn.peak) }) : tokens(turn.peak);

const growthText = (turn: ContextTurn, t: TFunction) =>
  turn.growth != null ? compactChange(turn.growth) : turn.break_reason ? t(`usage.context.break.${turn.break_reason}`) : "—";

const compactionsText = (turn: ContextTurn, t: TFunction) => turn.compactions.map(({ before, after }) =>
  before != null && after != null ? t("usage.context.compactedFromTo", { before: compact(before), after: compact(after) })
    : before != null ? t("usage.context.compactedFrom", { before: compact(before) })
    : t("usage.context.compacted")).join("; ");

/** O turno numa frase, para o leitor de tela. */
const turnText = (turn: ContextTurn, t: TFunction) => [
  t("usage.context.turn", { turn: turn.turn }),
  turn.start != null && `${t("usage.context.start")}: ${count(turn.start)}`,
  `${t("usage.context.peak")}: ${peakText(turn, t)}`,
  `${t("usage.context.end")}: ${tokens(turn.end)}`,
  `${t("usage.context.growthShort")}: ${growthText(turn, t)}`,
  compactionsText(turn, t),
  turn.reconstructed && t("usage.context.reconstructed"),
].filter(Boolean).join(". ");

export function UsageContextDetail({ task, title, from }: { task: ContextTask; title: string; from: string }) {
  const { t } = useTranslation();
  const query = useContextTurns(task.task_id, from);
  const colors = useChartColors();
  // Pelo número do turno, para a escolha não andar quando chega outro. Sem escolha, vale o último.
  const [picked, setPicked] = useState<number | null>(null);
  const turns = query.data?.turns;
  if (query.isError && !turns) return <p role="alert" className="text-failed text-sm">{t("usage.context.turnsError")}</p>;
  if (!turns) return <p role="status" className="text-muted-fg text-sm">{t("usage.context.loading")}</p>;
  const found = turns.findIndex((turn) => turn.turn === picked);
  const index = found < 0 ? turns.length - 1 : found;
  const turn = turns[index];
  if (!turn) return <p className="text-muted-fg text-sm">{t("usage.context.empty")}</p>;
  return (
    // A cor da marca do agent, ou a da paleta escolhida para os gráficos.
    <div data-brand={AGENT_BRAND[task.agent]} style={colors ? { "--brand": "var(--chart-1)" } as CSSProperties : undefined} className="flex min-w-0 flex-col gap-4">
      <ContextChart turns={turns} index={index} title={title} onPick={(i) => setPicked(turns[i]!.turn)} />
      <div className="grid min-w-0 gap-4 @3xl:grid-cols-[minmax(0,16rem)_minmax(0,1fr)]">
        <section aria-live="polite" className="flex min-w-0 flex-col gap-2">
          <h3 className="text-sm font-semibold">{t("usage.context.turn", { turn: turn.turn })}</h3>
          <p className="text-muted-fg text-xs">{dateTime(turn.at)}{turn.model && ` · ${turn.model}`}</p>
          <TurnFigures turn={turn} />
          {turn.reconstructed && <p className="text-muted-fg text-xs">{t("usage.context.reconstructedHint")}</p>}
        </section>
        <Composition turn={turn} task={task} />
      </div>
      <Disclosure triggerClassName="p-0 text-xs font-medium" summary={t("usage.context.table")}>
        <TurnsTable turns={turns} title={title} />
      </Disclosure>
    </div>
  );
}

function TurnFigures({ turn }: { turn: ContextTurn }) {
  const { t } = useTranslation();
  const compactions = compactionsText(turn, t);
  const row = (label: string, value: ReactNode) => (
    <div className="flex items-baseline justify-between gap-4">
      <dt className="text-muted-fg shrink-0">{label}</dt>
      <dd className="text-right tabular-nums">{value}</dd>
    </div>
  );
  return (
    <dl className="flex flex-col gap-0.5 text-xs">
      {row(t("usage.context.start"), tokens(turn.start))}
      {row(t("usage.context.peak"), peakText(turn, t))}
      {row(t("usage.context.end"), tokens(turn.end))}
      {row(t("usage.context.growthShort"), growthText(turn, t))}
      {compactions && row(t("usage.context.compactions"), compactions)}
    </dl>
  );
}

/**
 * O contexto por turno: a coluna é o pico, e a linha liga os fins que o daemon comparou. Uma quebra não ganha linha: a
 * queda pareceria economia. O gráfico inteiro é um controle só, com as setas escolhendo o turno.
 */
function ContextChart({ turns, index, title, onPick }: { turns: ContextTurn[]; index: number; title: string; onPick: (index: number) => void }) {
  const { t } = useTranslation();
  const [hover, setHover] = useState<number | null>(null);
  const scale = useMemo(() => contextScale(turns), [turns]);
  const last = turns.length - 1;
  const at = (event: { clientX: number; currentTarget: HTMLElement }) => {
    const box = event.currentTarget.getBoundingClientRect();
    return Math.min(last, Math.max(0, Math.floor(((event.clientX - box.left) / (box.width || 1)) * turns.length)));
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const next = { ArrowLeft: index - 1, ArrowDown: index - 1, ArrowRight: index + 1, ArrowUp: index + 1,
      PageDown: index - 10, PageUp: index + 10, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    setHover(null);
    onPick(Math.min(last, Math.max(0, next)));
  };
  const tip = hover == null ? undefined : turns[hover];
  const middle = hover == null ? 0 : ((hover + 0.5) / turns.length) * 100;
  return (
    <figure className="flex min-w-0 flex-col gap-2">
      <figcaption className="text-muted-fg flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
        <span className="text-fg text-sm font-semibold">{t("usage.context.chart")}</span>
        <span className="flex items-center gap-1.5"><span aria-hidden className="bg-brand h-0.5 w-3" />{t("usage.context.end")}</span>
        {turns.some((turn) => !turn.reconstructed) && (
          <span className="flex items-center gap-1.5"><span aria-hidden className="bg-brand/25 size-2.5" />{t("usage.context.peak")}</span>
        )}
        {turns.some((turn) => turn.reconstructed) && (
          <span className="flex items-center gap-1.5"><span aria-hidden className="border-brand/60 size-2.5 border border-dashed" />{t("usage.context.peakAtLeast")}</span>
        )}
        {scale.inView && <span className="flex items-center gap-1.5"><span aria-hidden className="border-fg w-3 border-t border-dashed" />{t(`usage.context.cap.${scale.cap!.kind}`)}</span>}
        {turns.some((turn) => turn.compactions.length > 0) && (
          <span className="flex items-center gap-1.5"><ArchiveIcon aria-hidden className="text-fg size-3" />{t("usage.context.compaction")}</span>
        )}
      </figcaption>
      <div className="relative">
        <div role="slider" tabIndex={0} aria-label={t("usage.context.chartOf", { title })}
          aria-valuemin={1} aria-valuemax={turns.length} aria-valuenow={index + 1} aria-valuetext={turnText(turns[index]!, t)}
          onKeyDown={onKeyDown} onPointerMove={(event) => setHover(at(event))} onPointerLeave={() => setHover(null)}
          onClick={(event) => onPick(at(event))}
          className="focus-visible:outline-primary relative h-48 cursor-pointer focus-visible:outline-2 focus-visible:outline-offset-2">
          <span aria-hidden className="bg-muted absolute inset-y-0 min-w-0.5" style={{ left: `${(index / turns.length) * 100}%`, width: `${100 / turns.length}%` }} />
          {hover != null && hover !== index && (
            <span aria-hidden className="bg-muted/60 absolute inset-y-0 min-w-0.5" style={{ left: `${(hover / turns.length) * 100}%`, width: `${100 / turns.length}%` }} />
          )}
          <Plot turns={turns} max={scale.max} />
          {scale.inView && (
            <span aria-hidden className="border-fg/70 pointer-events-none absolute inset-x-0 border-t border-dashed" style={{ bottom: `${(scale.cap!.tokens / scale.max) * 100}%` }}>
              <span className="bg-bg absolute top-0.5 right-0 px-1 text-[10px] tabular-nums">{t(`usage.context.cap.${scale.cap!.kind}`)}: {compact(scale.cap!.tokens)}</span>
            </span>
          )}
          {turns[index]!.end != null && (
            <span aria-hidden className="border-bg bg-brand pointer-events-none absolute size-2.5 -translate-x-1/2 translate-y-1/2 rounded-pill border-2"
              style={{ left: `${((index + 0.5) / turns.length) * 100}%`, bottom: `${(turns[index]!.end! / scale.max) * 100}%` }} />
          )}
        </div>
        {tip && (
          <div role="tooltip" className="bg-bg border-line pointer-events-none absolute top-2 z-20 w-max max-w-[min(20rem,90%)] min-w-48 rounded-md border px-3 py-2 text-xs shadow-md"
            style={{ left: `${middle}%`, transform: `translateX(-${middle}%)` }}>
            <p className="mb-1 font-medium">{t("usage.context.turn", { turn: tip.turn })}</p>
            <TurnFigures turn={tip} />
          </div>
        )}
      </div>
      <Ticks turns={turns} />
      {scale.cap && !scale.inView && (
        <p className="text-muted-fg text-xs">{t(`usage.context.capAbove.${scale.cap.kind}`, { total: compact(scale.cap.tokens) })}</p>
      )}
    </figure>
  );
}

/** As colunas, a linha e as marcas. À parte do resto, para passar o mouse num gráfico longo não o redesenhar. */
const Plot = memo(function Plot({ turns, max }: { turns: ContextTurn[]; max: number }) {
  const width = 100 / turns.length;
  const y = (value: number) => 100 - (value / max) * 100;
  const path = turns.flatMap((turn, i) => (joinsPrevious(turns, i)
    ? [`M${(i - 0.5) * width} ${y(turns[i - 1]!.end!)}L${(i + 0.5) * width} ${y(turn.end!)}`] : [])).join("");
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0">
      <span className="text-muted-fg bg-bg absolute top-0 left-0 z-10 pe-1 text-[10px] tabular-nums">{compact(max)}</span>
      <span className="border-line/60 absolute inset-x-0 top-0 border-t border-dashed" />
      <span className="border-line absolute inset-x-0 bottom-0 border-t" />
      {turns.map((turn, i) => turn.peak != null && (
        <span key={turn.turn} data-peak={turn.reconstructed ? "minimum" : "measured"}
          className={cx("absolute bottom-0", turn.reconstructed ? "border-brand/60 border-x border-t border-dashed" : "bg-brand/25")}
          style={{ left: `${(i + 0.15) * width}%`, width: `${width * 0.7}%`, height: `${(turn.peak / max) * 100}%` }} />
      ))}
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="text-brand absolute inset-0 size-full overflow-visible">
        <path data-line d={path} fill="none" stroke="currentColor" strokeWidth={2} vectorEffect="non-scaling-stroke" />
      </svg>
      {turns.map((turn, i) => turn.end != null
        && (turns.length <= DOTS || (!joinsPrevious(turns, i) && !(i + 1 < turns.length && joinsPrevious(turns, i + 1)))) && (
        <span key={turn.turn} className="bg-brand absolute size-1 -translate-x-1/2 translate-y-1/2 rounded-pill"
          style={{ left: `${(i + 0.5) * width}%`, bottom: `${(turn.end / max) * 100}%` }} />
      ))}
      {turns.map((turn, i) => turn.compactions.length > 0 && (
        <span key={turn.turn} data-compaction className="border-fg/50 absolute inset-y-0 border-s border-dotted" style={{ left: `${(i + 0.5) * width}%` }}>
          <ArchiveIcon className="text-fg bg-bg absolute top-4 size-3 -translate-x-1/2" />
        </span>
      ))}
    </div>
  );
});

function Ticks({ turns }: { turns: ContextTurn[] }) {
  const ticks = turnTicks(turns.length);
  return (
    <div aria-hidden className="text-muted-fg relative h-3 text-[10px] tabular-nums">
      {turns.map((turn, i) => ticks.has(i) && (
        <span key={turn.turn} className="absolute -translate-x-1/2" style={{ left: `${((i + 0.5) / turns.length) * 100}%` }}>{turn.turn}</span>
      ))}
    </div>
  );
}

function Composition({ turn, task }: { turn: ContextTurn; task: ContextTask }) {
  const { t } = useTranslation();
  const informs = useAgentFeature()(task.agent, "context_breakdown");
  const shares = useMemo(() => contextShares(turn.groups ?? []), [turn.groups]);
  const total = shares.reduce((sum, share) => sum + share.tokens, 0);
  return (
    <section className="flex min-w-0 flex-col gap-2">
      <h3 className="text-sm font-semibold">{t("usage.context.parts", { turn: turn.turn })}</h3>
      {shares.length === 0 ? (
        <p className="text-muted-fg text-xs">
          {turn.reconstructed && informs ? t("usage.context.partsOld")
            : informs ? t("usage.context.partsSilent", { agent: AGENT_LABEL[task.agent] })
            : t("usage.context.partsMissing", { agent: AGENT_LABEL[task.agent] })}
        </p>
      ) : (
        <>
          <p className="text-muted-fg text-xs">{t("usage.context.partsHint", { agent: AGENT_LABEL[task.agent], total: compact(total) })}</p>
          {/* Outro turno começa com os grupos fechados. */}
          <ul key={turn.turn} className="flex flex-col gap-1.5 text-xs">
            {shares.map((share) => <Share key={share.kind} share={share} total={total} />)}
          </ul>
        </>
      )}
    </section>
  );
}

function Share({ share, total }: { share: ContextShare; total: number }) {
  const { t } = useTranslation();
  const part = total > 0 ? (share.tokens / total) * 100 : 0;
  const line = (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5 font-normal">
      <span className="flex items-baseline justify-between gap-3">
        <span className="min-w-0 truncate">{t(`usage.context.part.${share.kind}`)}</span>
        <span className="text-muted-fg shrink-0 tabular-nums" title={count(share.tokens)}>{compact(share.tokens)} · {percent(part)}</span>
      </span>
      <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
        <span className="bg-brand block h-full" style={{ width: `${part}%` }} />
      </span>
    </span>
  );
  // Um grupo só e sem itens não tem mais o que mostrar.
  if (share.groups.length < 2 && !share.groups[0]?.items?.length) return <li className="flex ps-5.5">{line}</li>;
  return (
    <li>
      <Disclosure triggerClassName="items-center p-0 text-xs" summary={line}>
        <div className="flex flex-col gap-2 py-1 ps-5.5">
          {share.groups.map((group) => {
            const items = (group.items ?? []).slice(0, ITEMS);
            const rest = (group.items?.length ?? 0) - items.length;
            return (
              <div key={group.name} className="min-w-0">
                <p className="flex justify-between gap-3">
                  <span className="min-w-0 truncate">{group.name}</span>
                  <span className="text-muted-fg shrink-0 tabular-nums">{count(group.tokens)}</span>
                </p>
                {items.length > 0 && (
                  <ul className="text-muted-fg border-line mt-0.5 border-s ps-2">
                    {items.map((item) => (
                      <li key={item.name} className="flex justify-between gap-3">
                        <span className="min-w-0 truncate" title={item.name}>{item.name}</span>
                        <span className="shrink-0 tabular-nums">{count(item.tokens)}</span>
                      </li>
                    ))}
                    {rest > 0 && <li>{t("usage.context.moreItems", { count: rest })}</li>}
                  </ul>
                )}
              </div>
            );
          })}
        </div>
      </Disclosure>
    </li>
  );
}

function TurnsTable({ turns, title }: { turns: ContextTurn[]; title: string }) {
  const { t } = useTranslation();
  return (
    <div tabIndex={0} role="region" aria-label={t("usage.context.tableOf", { title })} className="focus-visible:outline-primary mt-2 max-h-80 overflow-auto focus-visible:outline-2">
      <table className="w-full text-xs">
        <thead className="text-muted-fg bg-bg sticky top-0 text-left">
          <tr>
            {(["turnColumn", "start", "peak", "end", "growthShort", "compactions"] as const).map((key) => (
              <th key={key} scope="col" className="py-1 pe-3 font-normal whitespace-nowrap">{t(`usage.context.${key}`)}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {turns.map((turn) => (
            <tr key={turn.turn} className="border-line border-t align-top tabular-nums">
              <th scope="row" className="py-1 pe-3 text-left font-normal">{turn.turn}</th>
              <td className="py-1 pe-3">{tokens(turn.start)}</td>
              <td className="py-1 pe-3 whitespace-nowrap">{peakText(turn, t)}</td>
              <td className="py-1 pe-3">{tokens(turn.end)}</td>
              <td className="min-w-40 py-1 pe-3">{growthText(turn, t)}</td>
              <td className="min-w-32 py-1">{compactionsText(turn, t) || "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
