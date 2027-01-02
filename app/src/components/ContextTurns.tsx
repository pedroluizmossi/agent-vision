// O que a tela Uso e a conversa têm em comum sobre o contexto de um turno: os textos, os números da dica, as linhas da composição e
// o cursor do gráfico.
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { ContextTurn } from "@/api";
import { cx } from "@/lib/cx";
import { count, percent } from "@/lib/format";
import type { ContextShare } from "@/lib/usage-context";
import { compact, compactChange } from "@/lib/usage-format";
import { Disclosure } from "./Disclosure";

/** Itens mostrados de cada grupo da composição. */
const ITEMS = 10;

export const tokens = (value: number | null) => (value == null ? "—" : count(value));

export const peakText = (turn: ContextTurn, t: TFunction) =>
  turn.reconstructed && turn.peak != null ? t("usage.context.atLeast", { value: count(turn.peak) }) : tokens(turn.peak);

export const growthText = (turn: ContextTurn, t: TFunction) =>
  turn.growth != null ? compactChange(turn.growth) : turn.break_reason ? t(`usage.context.break.${turn.break_reason}`) : "—";

export const compactionsText = (turn: ContextTurn, t: TFunction) => turn.compactions.map(({ before, after }) =>
  before != null && after != null ? t("usage.context.compactedFromTo", { before: compact(before), after: compact(after) })
    : before != null ? t("usage.context.compactedFrom", { before: compact(before) })
    : t("usage.context.compacted")).join("; ");

/** O turno numa frase, para o leitor de tela. */
export const turnText = (turn: ContextTurn, t: TFunction) => [
  t("usage.context.turn", { turn: turn.turn }),
  turn.start != null && `${t("usage.context.start")}: ${count(turn.start)}`,
  `${t("usage.context.peak")}: ${peakText(turn, t)}`,
  `${t("usage.context.end")}: ${tokens(turn.end)}`,
  `${t("usage.context.growthShort")}: ${growthText(turn, t)}`,
  compactionsText(turn, t),
  turn.reconstructed && t("usage.context.reconstructed"),
].filter(Boolean).join(". ");

export function TurnFigures({ turn }: { turn: ContextTurn }) {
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

/** O gráfico inteiro é um controle só: o mouse lê o turno embaixo dele, em qualquer altura, e as setas escolhem. */
export function useTurnCursor(length: number, index: number, onPick: (index: number) => void) {
  const [hover, setHover] = useState<number | null>(null);
  const last = length - 1;
  const at = (event: { clientX: number; currentTarget: HTMLElement }) => {
    const box = event.currentTarget.getBoundingClientRect();
    return Math.min(last, Math.max(0, Math.floor(((event.clientX - box.left) / (box.width || 1)) * length)));
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const next = { ArrowLeft: index - 1, ArrowDown: index - 1, ArrowRight: index + 1, ArrowUp: index + 1,
      PageDown: index - 10, PageUp: index + 10, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    setHover(null);
    onPick(Math.min(last, Math.max(0, next)));
  };
  return {
    hover,
    handlers: {
      onKeyDown,
      onPointerMove: (event: { clientX: number; currentTarget: HTMLElement }) => setHover(at(event)),
      onPointerLeave: () => setHover(null),
      onClick: (event: { clientX: number; currentTarget: HTMLElement }) => onPick(at(event)),
    },
  };
}

/** Um tipo da composição: a parte dele e, aberto, os maiores itens. `bar`: a cor; `items`: quantos mostrar de cada grupo. */
export function Share({ share, total, bar = "bg-brand", items: most = ITEMS, plain }: {
  share: ContextShare;
  total: number;
  bar?: string;
  items?: number;
  /** Num grupo só, os itens sem o nome dele, que repetiria o tipo. */
  plain?: boolean;
}) {
  const { t } = useTranslation();
  const part = total > 0 ? (share.tokens / total) * 100 : 0;
  const line = (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5 font-normal">
      <span className="flex items-baseline justify-between gap-3">
        <span className="min-w-0 truncate">{t(`usage.context.part.${share.kind}`)}</span>
        <span className="text-muted-fg shrink-0 tabular-nums" title={count(share.tokens)}>{compact(share.tokens)} · {percent(part)}</span>
      </span>
      <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
        <span className={cx("block h-full", bar)} style={{ width: `${part}%` }} />
      </span>
    </span>
  );
  // Um grupo só e sem itens não tem mais o que mostrar.
  if (share.groups.length < 2 && !share.groups[0]?.items?.length) return <li className="flex ps-5.5">{line}</li>;
  return (
    <li>
      <Disclosure triggerClassName={cx("items-center p-0 text-xs", plain && "min-h-0")} summary={line}>
        <div className={cx("flex flex-col gap-2 py-1 ps-5.5", plain && "text-xs")}>
          {share.groups.map((group) => {
            const bare = plain && share.groups.length === 1;
            const items = (group.items ?? []).slice(0, most);
            const rest = (group.items?.length ?? 0) - items.length;
            return (
              <div key={group.name} className="min-w-0">
                {!bare && <p className="flex justify-between gap-3">
                  <span className="min-w-0 truncate">{group.name}</span>
                  <span className="text-muted-fg shrink-0 tabular-nums">{count(group.tokens)}</span>
                </p>}
                {items.length > 0 && (
                  <ul className={cx("text-muted-fg", bare ? "flex flex-col gap-1" : "border-line mt-0.5 border-s ps-2")}>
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

