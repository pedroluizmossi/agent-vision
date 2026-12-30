import { cloneElement, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { ChevronDownIcon, ChevronRightIcon, CircleXIcon, CornerDownRightIcon, FileCheckIcon, UserIcon } from "lucide-react";
import { AGENT_SHORT_LABEL, type AgentKind, type AgentMessage, type NodeRef, type Task } from "@/api";
import { commsLanes, commsTeams, messageLine, messageTime, participantColor, pendingReason, receiverKey, sameNode, senderKey, USER_KEY, type CommsLane, type CommsLaneRow, type CommsTeam, type CommsTreeItem } from "@/lib/comms";
import { cx } from "@/lib/cx";
import { dateTime, elapsed, shortId, timeOfDay } from "@/lib/format";
import { CommsExpand } from "./CommsExpand";
import { Markdown } from "./Content";
import { TaskFace } from "./TaskFace";

/** Largura mínima de uma raia e da coluna da hora, em rem: com mais agents do que cabe, o diagrama rola de lado. */
const LANE_REM = 8.5;
const TIME_REM = 4.5;

export interface LaneNames {
  current: NodeRef;
  title: (node: NodeRef) => string | null;
  agent: (node: NodeRef) => AgentKind | null;
  task: (node: NodeRef) => Task | null;
  link: (node: NodeRef) => ReactElement<{ className?: string; title?: string; children?: ReactNode }>;
}

export const laneColor = (lane: Pick<CommsLane, "key" | "name">) => ({ "--chat": participantColor(lane.name || lane.key) }) as CSSProperties;
const TEXT = "text-[color-mix(in_oklab,var(--chat)_75%,var(--color-fg))]";

/**
 * As mensagens como um diagrama de sequência: uma raia por agent e uma seta por mensagem, de cima para baixo no
 * tempo. Seta tracejada ainda não foi lida; vermelha falhou. Clicar abre o texto inteiro embaixo dela.
 */
export function CommsLanes({ messages, names, root }: { messages: AgentMessage[]; names: LaneNames; root: CommsTreeItem | null }) {
  const { t } = useTranslation();
  const [hidden, setHidden] = useState<ReadonlySet<string>>(() => new Set());
  const { order, teams } = useMemo(() => commsTeams(root), [root]);
  const all = useMemo(() => commsLanes(messages, order).lanes, [messages, order]);
  const toggleTeam = (team: CommsTeam) => {
    const closed = team.members.every((key) => hidden.has(key));
    setHidden(new Set(closed ? [...hidden].filter((key) => !team.members.includes(key)) : [...hidden, ...team.members]));
  };
  const layout = { names, order, teams, hidden, onToggleTeam: toggleTeam };
  const shown = useMemo(
    () => messages.filter((m) => !hidden.has(senderKey(m)) && !hidden.has(receiverKey(m))),
    [messages, hidden],
  );
  const labels = laneLabels(all, names, t);
  const toggle = (key: string) => {
    const next = new Set(hidden);
    if (!next.delete(key)) next.add(key);
    setHidden(next);
  };
  const omitted = messages.length - shown.length;
  // Com duas raias não há o que esconder.
  const filter = all.length > 2 && (
    <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label={t("comms.lanes.filter")}>
      {all.map((lane, i) => {
        const on = !hidden.has(lane.key);
        const agent = lane.node && names.agent(lane.node);
        // Dois agents com o mesmo papel só se distinguem pela CLI.
        const twin = labels.filter((other) => other === labels[i]).length > 1;
        return (
          <button
            key={lane.key}
            type="button"
            aria-pressed={on}
            onClick={() => toggle(lane.key)}
            style={laneColor(lane)}
            className={cx(
              "inline-flex max-w-full items-center gap-1.5 rounded-pill border px-2 py-0.5 text-xs",
              on ? "border-[color-mix(in_oklab,var(--chat)_45%,transparent)]" : "border-line text-muted-fg border-dashed line-through",
            )}
          >
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", on ? "bg-[var(--chat)]" : "bg-muted-fg opacity-40")} />
            <span className="truncate">{twin && agent ? `${labels[i]} · ${AGENT_SHORT_LABEL[agent]}` : labels[i]}</span>
          </button>
        );
      })}
      {hidden.size > 0 && (
        <>
          <button type="button" onClick={() => setHidden(new Set())} className="px-1 text-xs underline">{t("comms.lanes.showAll")}</button>
          {omitted > 0 && <span className="text-muted-fg text-xs">{t("comms.lanes.omitted", { count: omitted })}</span>}
        </>
      )}
    </div>
  );
  return (
    <CommsExpand title={t("comms.lanes")}>
      {(expanded) => (
        <>
          {filter}
          <Lanes messages={shown} {...layout} className={expanded ? "min-h-0 flex-1" : "max-h-[40rem]"} />
        </>
      )}
    </CommsExpand>
  );
}

export function laneLabels(lanes: Pick<CommsLane, "key" | "node" | "name">[], names: LaneNames, t: TFunction): string[] {
  return lanes.map(({ key, node, name }) => {
    if (key === USER_KEY) return t("comms.you");
    if (!node) return name || t("comms.unknown");
    if (sameNode(node, names.current)) return t("comms.thisNode");
    return names.task(node)?.role || name || names.task(node)?.title || names.title(node)
      || t(node.kind === "task" ? "comms.task" : "comms.session", { id: shortId(node.id) });
  });
}

function Lanes({ messages, names, order, teams, hidden, onToggleTeam, className }: {
  messages: AgentMessage[];
  names: LaneNames;
  order: ReadonlyMap<string, number>;
  teams: CommsTeam[];
  hidden: ReadonlySet<string>;
  onToggleTeam: (team: CommsTeam) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  const { lanes, rows } = useMemo(() => commsLanes(messages, order), [messages, order]);
  const [open, setOpen] = useState<string | null>(null);

  const labels = laneLabels(lanes, names, t);

  // A faixa de cada equipe cobre quem delegou e os dele que estão à mostra, que a ordem da árvore deixa lado a lado.
  const bands = teams.flatMap((team) => {
    const start = lanes.findIndex((lane) => lane.key === team.lead);
    if (start < 0) return [];
    const size = 1 + lanes.filter((lane) => team.members.includes(lane.key)).length;
    return [{ team, start, size, closed: team.members.every((key) => hidden.has(key)) }];
  });

  // Abre nas mensagens mais novas e continua nelas enquanto a pessoa não rolar para cima.
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    if (box.current && atEnd.current) box.current.scrollTop = box.current.scrollHeight;
  }, [messages]);

  if (rows.length === 0) return <p className="text-muted-fg text-sm">{t("comms.lanes.none")}</p>;

  return (
    <div
      ref={box}
      onScroll={({ currentTarget: el }) => { atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24; }}
      className={cx("border-line overflow-auto rounded-lg border", className)} role="group" aria-label={t("comms.lanes")}>
      <div style={{ minWidth: `${TIME_REM + lanes.length * LANE_REM}rem` }}>
        <div className="bg-bg border-line sticky top-0 z-10 border-b" style={{ paddingInlineStart: `${TIME_REM}rem` }}>
          {bands.length > 0 && (
            <div className="relative h-7">
              {bands.map(({ team, start, size, closed }) => {
                const Icon = closed ? ChevronRightIcon : ChevronDownIcon;
                return (
                  <button
                    key={team.lead}
                    type="button"
                    aria-expanded={!closed}
                    onClick={() => onToggleTeam(team)}
                    style={{ ...laneColor(lanes[start]), left: `${(start / lanes.length) * 100}%`, width: `${(size / lanes.length) * 100}%` }}
                    className="absolute inset-y-0 px-1 pt-1"
                  >
                    <span className={cx("flex h-full items-center justify-center gap-1 rounded-sm bg-[color-mix(in_oklab,var(--chat)_15%,transparent)] px-1 text-xs", TEXT)}>
                      <Icon aria-hidden className="size-3 shrink-0" />
                      <span className="truncate">{t(closed ? "comms.lanes.teamClosed" : "comms.lanes.team", { name: labels[start], count: team.members.length })}</span>
                    </span>
                  </button>
                );
              })}
            </div>
          )}
          <div className="flex">
            {lanes.map((lane, i) => (
              <LaneHead key={lane.key} lane={lane} label={labels[i]} names={names} />
            ))}
          </div>
        </div>
        <div className="relative py-2">
          <div aria-hidden className="absolute inset-y-0 end-0 flex" style={{ insetInlineStart: `${TIME_REM}rem` }}>
            {lanes.map((lane) => (
              <div key={lane.key} style={laneColor(lane)} className="flex flex-1 justify-center">
                <span className="w-px bg-[color-mix(in_oklab,var(--chat)_40%,transparent)]" />
              </div>
            ))}
          </div>
          <ol className="relative flex flex-col">
            {rows.map((row) => (
              <LaneRow
                key={row.message.id}
                row={row}
                lanes={lanes}
                labels={labels}
                open={open === row.message.id}
                onToggle={() => setOpen(open === row.message.id ? null : row.message.id)}
              />
            ))}
          </ol>
        </div>
      </div>
    </div>
  );
}

function LaneHead({ lane, label, names }: { lane: CommsLane; label: string; names: LaneNames }) {
  const { node } = lane;
  const task = node && names.task(node);
  const agent = node && names.agent(node);
  const text = <span className={cx("block truncate text-sm font-semibold", TEXT)}>{label}</span>;
  return (
    <div style={laneColor(lane)} className="flex min-w-0 flex-1 flex-col items-center gap-1 px-1 py-2 text-center">
      {lane.key === USER_KEY && <UserIcon aria-hidden className={cx("size-6", TEXT)} />}
      {task && <TaskFace task={task} size="sm" metadata />}
      {node && !sameNode(node, names.current)
        ? cloneElement(names.link(node), { className: "block max-w-full min-w-0", title: `${label} · ${shortId(node.id)}` }, text)
        : text}
      {agent && <span className="text-muted-fg max-w-full truncate text-xs">{AGENT_SHORT_LABEL[agent]}</span>}
    </div>
  );
}

function LaneRow({ row, lanes, labels, open, onToggle }: {
  row: CommsLaneRow;
  lanes: CommsLane[];
  labels: string[];
  open: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const { message: m, from, to, gap } = row;
  const at = messageTime(m);
  const reason = pendingReason(m);
  const failed = reason === "failed";
  const left = Math.min(from, to);
  // Para si mesmo: um traço curto na própria raia.
  const width = Math.abs(from - to) || 0.4;
  const kind = m.handback ? t("comms.handback") : m.tag ? t(`comms.tag.${m.tag}`) : null;
  const body = m.content === "encrypted" ? t("comms.encrypted") : m.body ? messageLine(m.body) : t("comms.missing");
  const state = reason ? t(`comms.pending.${reason}`) : null;
  const label = [at && timeOfDay(at), t("comms.lanes.arrow", { from: labels[from], to: labels[to] }), kind, state, body].filter(Boolean).join(", ");
  return (
    <li style={laneColor(lanes[from])}>
      {gap !== null && (
        <p className="text-muted-fg my-1 flex items-center gap-2 px-2 text-xs">
          <span aria-hidden className="border-line flex-1 border-t border-dashed" />
          {t("comms.lanes.gap", { time: elapsed(gap) })}
          <span aria-hidden className="border-line flex-1 border-t border-dashed" />
        </p>
      )}
      <button
        type="button"
        aria-expanded={open}
        aria-label={label}
        title={kind ? `${kind}: ${body}` : body}
        onClick={onToggle}
        className={cx("hover:bg-muted/60 flex w-full items-stretch text-start", open && "bg-muted/60")}
      >
        <span className="text-muted-fg shrink-0 self-end px-2 pb-1 text-xs tabular-nums" style={{ width: `${TIME_REM}rem` }}>
          {at ? timeOfDay(at) : ""}
        </span>
        <span className="relative h-11 min-w-0 flex-1">
          <span
            className="absolute inset-y-0 flex flex-col justify-end pb-2"
            style={{ left: `${((left + 0.5) / lanes.length) * 100}%`, width: `${(width / lanes.length) * 100}%` }}
          >
            <span className="flex min-w-0 items-center justify-center gap-1 px-2 pb-0.5 text-xs">
              {failed && <CircleXIcon aria-hidden className="text-failed size-3 shrink-0" />}
              {m.handback && <FileCheckIcon aria-hidden className="text-completed size-3 shrink-0" />}
              {m.tag === "instruction" && <CornerDownRightIcon aria-hidden className="text-muted-fg size-3 shrink-0" />}
              <span className="bg-bg min-w-0 truncate rounded-sm px-1">
                {kind && !m.handback && (m.tag === "question" || m.tag === "urgent_notice" || m.tag === "finding") && <span className="text-muted-fg">{kind}: </span>}
                {body}
              </span>
            </span>
            <span
              aria-hidden
              className={cx(
                "relative block border-t-2",
                failed ? "border-failed text-failed" : "border-[var(--chat)] text-[var(--chat)]",
                reason && "border-dashed",
              )}
            >
              <span
                className={cx(
                  "absolute -top-[5px] size-0 border-y-4 border-y-transparent",
                  to >= from ? "right-0 border-l-[7px] border-l-current" : "left-0 border-r-[7px] border-r-current",
                )}
              />
            </span>
          </span>
        </span>
      </button>
      {open && (
        <div className="bg-bg border-line relative mx-2 my-1 flex flex-col gap-2 rounded-lg border px-3 py-2 text-sm">
          <p className="text-muted-fg flex flex-wrap items-center gap-x-2 text-xs">
            <span className={cx("font-semibold", TEXT)}>{t("comms.lanes.arrow", { from: labels[from], to: labels[to] })}</span>
            {kind && <span>{kind}</span>}
            {state && <span className={failed ? "text-failed" : "text-queued"}>{state}</span>}
            {at && <time dateTime={at} className="tabular-nums">{dateTime(at)}</time>}
          </p>
          {m.content === "encrypted" ? (
            <p className="text-muted-fg">{t("comms.encryptedHint")}</p>
          ) : m.body ? (
            <Markdown text={m.body} className="min-w-0 wrap-anywhere" />
          ) : (
            <p className="text-muted-fg">{t("comms.missing")}</p>
          )}
        </div>
      )}
    </li>
  );
}
