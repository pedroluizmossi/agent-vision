import { cloneElement, memo, useEffect, useMemo, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Background, BackgroundVariant, BaseEdge, ConnectionMode, Handle, MarkerType, Panel, Position, ReactFlow, ReactFlowProvider, getSmoothStepPath, useReactFlow,
  type Edge, type EdgeProps, type Node, type NodeHandle, type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import type { TFunction } from "i18next";
import { CircleXIcon, CornerDownRightIcon, GitMergeIcon, RepeatIcon, ShieldAlertIcon, ShieldCheckIcon, ShieldQuestionIcon, SquareArrowOutUpRightIcon, FileCheckIcon, MessageCircleQuestionIcon, MessagesSquareIcon, MinusIcon, PlusIcon, ScanIcon, UserIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { AGENT_SHORT_LABEL, isSettled, type AgentMessage, type Task, type TaskStatus } from "@/api";
import type { CommsReview } from "@/bindings/core";
import { useNow } from "@/hooks/use-now";
import { useElementWidth } from "@/hooks/use-element-width";
import { commsFlow, messageLine, messagesOf, receiverKey, sameNode, senderKey, USER_KEY, type CommsFlowCard, type CommsTreeItem } from "@/lib/comms";
import { crosses, pointsOf, routeEdges, type Box, type Route } from "@/lib/edge-route";
import { panelsAsText } from "@/lib/agent-panel-text";
import { cx } from "@/lib/cx";
import { costText, taskParts, useCostDisplay, type CostDisplay } from "@/lib/cost";
import { questionsForUser } from "@/lib/asked-question";
import { sameSize, type CardChatState, type Grow } from "@/lib/live-chats";
import { useTaskReview } from "@/lib/daemon";
import { count, duration } from "@/lib/format";
import { AnswerQuestion } from "./AnswerQuestion";
import { TaskMenu } from "./menus/TaskMenu";
import { NowLine } from "./NowLine";
import { ResizeGrip } from "./HelpPanel";
import { CardChat, CardChatButton } from "./live-wall/CardChat";
import { LiveQuestion } from "./attention/AnswerRows";
import { needsUser, waitsForYou, waitText } from "./WaitReason";
import { CommsExpand } from "./CommsExpand";
import { laneColor, laneLabels, type LaneNames } from "./CommsLanes";
import { Ago } from "./LiveTime";
import { PlainButton } from "./PlainButton";
import { STATUS_COLOR, StatusDot } from "./StatusBadge";
import { TaskFace } from "./TaskFace";

// Tela larga: organograma de cima para baixo.
export const CARD = 264;
export const COLUMN = CARD + 28;
export const ROW = 270;
// Painel estreito: árvore com recuo, em tamanho real, e a margem à direita para as conversas de lado.
const NARROW = 720;
const INDENT = 26;
const MARGIN = 44;
export const HEIGHT = 176;
// No painel os cartões são largos: uma linha para o pedido e outra para a entrega bastam.
const NARROW_HEIGHT = 104;
// A linha das marcas (diff, revisão, pedidos), só em quem tem alguma.
const MARKS_HEIGHT = 22;
const USER_HEIGHT = 48;
// A linha de uma revisão passa por baixo dos dois cartões, a esta distância.
const REVIEW_OFFSET = 44;
const GAP = 16;
// Embaixo, o espaço das conversas entre irmãos e dos botões de zoom.
const FIT = { padding: { x: "28px", top: "28px", bottom: "72px" }, maxZoom: 1.1 } as const;
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;

type CardNode = Node<{
  card: CommsFlowCard;
  /** Abre a tarefa ou a sessão dele; ausente no que já está aberto e no usuário. */
  link: ReturnType<LaneNames["link"]> | null;
  label: string;
  cli: string | null;
  task: Task | null;
  width: number;
  narrow: boolean;
  height: number;
  /** No canvas do Ao vivo o cartão se arrasta por qualquer parte. */
  movable: boolean;
  /** A cor da faixa e da borda, em `--chat`: a do participante ou, no Ao vivo, a do estado. */
  tone: CSSProperties;
  /** No Ao vivo, quem terminou ou não tem estado chama menos atenção do que quem trabalha. */
  calm: boolean;
  /** Sem dar sinal há mais tempo que o limite de tarefa parada. */
  stalled: boolean;
  teamCost: string | null;
  /** A última revisão do trabalho dele. */
  review: CommsReview | null;
  /** No canvas do Ao vivo, o mini chat da tarefa; ausente em quem não é tarefa. */
  chat: CardChatState | null;
  selected: boolean;
  onSelect: () => void;
}, "agent">;

const NEUTRAL_LINE = "color-mix(in oklab, var(--color-fg) 35%, var(--color-line))";
// A conversa de lado atravessa a tela: mais forte, para dar para segui-la de um cartão ao outro.
const TALK_LINE = "color-mix(in oklab, var(--color-fg) 65%, var(--color-line))";

/** O estado que dá a cor do cartão no Ao vivo. Uma sessão ou um subagente da CLI só diz se está ativo; o usuário e o resumo não têm estado. */
const stateOf = (card: CommsFlowCard, task: Task | null): TaskStatus | null => task?.status ?? (card.live?.active ? "running" : null);

const isUser = (card: CommsFlowCard) => card.key === USER_KEY;
const heightOf = (card: CommsFlowCard, narrow: boolean) => (isUser(card) || card.note ? USER_HEIGHT : narrow ? NARROW_HEIGHT : HEIGHT);

function CardLine({ message, empty, icon, narrow, by }: { message: AgentMessage | null; empty: string; icon: ReactNode; narrow: boolean; by?: string }) {
  const { t } = useTranslation();
  const text = !message ? empty : message.content === "encrypted" ? t("comms.encrypted") : message.body ? messageLine(message.body) : t("comms.missing");
  return (
    <span className="flex min-w-0 items-start gap-1.5 text-xs leading-snug" title={message ? text : undefined}>
      {icon}
      <span className={cx("min-w-0 wrap-anywhere", narrow ? "line-clamp-1" : "line-clamp-2", !message && "text-muted-fg")}>{by && <strong className="font-semibold">{by}: </strong>}{text}</span>
    </span>
  );
}

const hasMarks = (card: CommsFlowCard, task: Task | null, review: CommsReview | null) => card.rounds > 1 || !!task?.worktree || !!review;

/** O que mudou no código, o resultado da revisão e quantas vezes o trabalho foi pedido. */
function CardMarks({ card, task, review }: { card: CommsFlowCard; task: Task; review: CommsReview | null }) {
  const { t } = useTranslation();
  const state = task.worktree?.state;
  const running = task.status === "running";
  const diff = useTaskReview(task.id, !!state && state !== "discarded", 30_000, running && state === "active" ? 30_000 : false).data;
  return (
    <span className="flex w-full min-w-0 items-center gap-1.5 overflow-hidden pe-[var(--card-tools,1.5rem)] text-xs whitespace-nowrap tabular-nums">
      {diff && (diff.additions > 0 || diff.deletions > 0) && (
        <span title={t("board.files", { count: diff.files.length + diff.omitted })}>
          <span className="text-completed">+{count(diff.additions)}</span> <span className="text-failed">−{count(diff.deletions)}</span>
        </span>
      )}
      {(state === "merged" || state === "discarded") && (
        <span className={cx("inline-flex items-center gap-1", state === "merged" ? "text-completed" : "text-muted-fg")}>
          {state === "merged" && <GitMergeIcon aria-hidden className="size-3" />}{t(`comms.flow.${state}`)}
        </span>
      )}
      {review && (
        <span className={cx("inline-flex items-center gap-1", review.approved ? "text-completed" : "text-failed")}>
          {review.approved ? <ShieldCheckIcon aria-hidden className="size-3" /> : <ShieldAlertIcon aria-hidden className="size-3" />}
          {reviewText(review, t)}
        </span>
      )}
      {card.rounds > 1 && (
        <span className="text-muted-fg inline-flex items-center gap-1" title={t("comms.flow.roundsHint")}>
          <RepeatIcon aria-hidden className="size-3" />{t("comms.flow.rounds", { n: count(card.rounds) })}
        </span>
      )}
    </span>
  );
}

const reviewText = (review: CommsReview, t: TFunction) =>
  review.approved ? t("comms.flow.approved") : review.findings > 0 ? t("comms.flow.findings", { count: review.findings }) : t("comms.flow.rejected");

/** Quanto tempo a tarefa levou (ou leva, se está rodando), quanto custou e, em quem delegou, quanto custou a equipe toda. */
function CardMeta({ task, teamCost }: { task: Task; teamCost: string | null }) {
  const { t } = useTranslation();
  const now = useNow(task.status === "running" ? 1000 : 60_000);
  const price = costText(taskParts(task), useCostDisplay());
  const parts = [task.started_at && duration(task, now), price, teamCost && t("comms.flow.teamCost", { cost: teamCost })].filter(Boolean);
  return (
    <span className="text-muted-fg mt-auto flex w-full flex-wrap gap-x-2 pe-[var(--card-tools,1.5rem)] text-xs tabular-nums">
      {parts.map((part) => <span key={part} className="whitespace-nowrap">{part}</span>)}
    </span>
  );
}

function AgentCard({ data: { card, link, label, cli, task, width, narrow, height, movable, tone, calm, stalled, teamCost, review, chat, selected, onSelect } }: NodeProps<CardNode>) {
  const { t } = useTranslation();
  const user = isUser(card);
  // Com o chat aberto, o cartão é só o cabeçalho: o resto está na conversa.
  const slim = user || !!card.note || !!chat?.open;
  const waits = !!task && needsUser(task);
  const queued = task ? waitText(task, t) : null;
  const question = card.answer?.tag === "question";
  const failed = task?.status === "failed" && !!card.answer;
  const Answer = failed ? CircleXIcon : question ? MessageCircleQuestionIcon : FileCheckIcon;
  const face = (
    <PlainButton
      aria-pressed={selected}
      onClick={onSelect}
      className={cx("pointer-events-auto flex w-full cursor-pointer flex-col gap-1.5 py-2 ps-3 text-start", chat?.open ? "shrink-0 pe-14" : "h-full pe-3", !movable && "nodrag")}
    >
      <span className="flex w-full min-w-0 items-center gap-2">
        {user ? <UserIcon aria-hidden className="size-5 shrink-0 text-[var(--chat)]" /> : task && <TaskFace task={task} size="xs" metadata />}
        <strong className={cx("min-w-0 truncate text-sm", card.note ? "text-muted-fg font-normal" : "font-semibold")}>{card.note ?? label}</strong>
        {cli && <span className="text-muted-fg shrink-0 text-xs">{cli}</span>}
        <span className="ms-auto flex shrink-0 items-center gap-2">
          {card.count > 0 && !chat?.open && <span className="text-muted-fg inline-flex items-center gap-1 text-xs tabular-nums" title={t("comms.treeMessages", { count: card.count })}>
            <MessagesSquareIcon aria-hidden className="size-3" />{count(card.count)}
          </span>}
          {task && <StatusDot status={task.status} />}
        </span>
      </span>
      {card.live && (
        <>
          <span className={cx("line-clamp-3 font-mono text-xs wrap-anywhere", card.live.active ? "text-running" : "text-muted-fg")}>{card.live.text}</span>
          <span className="text-muted-fg mt-auto text-xs">{card.live.source} · <Ago iso={card.live.at} /></span>
        </>
      )}
      {card.outside && !task && <span className="text-muted-fg text-xs">{t("comms.flow.outside")}</span>}
      {!slim && !card.live && !(card.outside && !task) && (
        <>
          <CardLine narrow={narrow} message={card.ask} by={card.ask?.author && senderKey(card.ask) !== card.parent ? card.ask.author.name : undefined} empty={task?.prompt ? messageLine(task.prompt) : t("comms.flow.noAsk")} icon={<CornerDownRightIcon aria-hidden className="text-muted-fg mt-px size-3.5 shrink-0" />} />
          {waits ? (
            <span role="status" className="text-waiting flex items-center gap-1.5 pe-24 text-xs font-medium">
              <ShieldQuestionIcon aria-hidden className="size-3.5 shrink-0" />
              <span className="line-clamp-2">{t("wait.permission")}</span>
            </span>
          ) : task?.status === "running" ? <NowLine task={task} stalled={stalled} /> : <CardLine
            narrow={narrow}
            message={card.answer}
            empty={queued ?? (task?.summary && isSettled(task.status) ? messageLine(panelsAsText(task.summary)) : t("comms.flow.noAnswer"))}
            icon={<Answer aria-hidden className={cx("mt-px size-3.5 shrink-0", !card.answer ? "text-muted-fg" : failed ? "text-failed" : question ? "text-waiting" : "text-completed")} />}
          />}
          {task && <CardMeta task={task} teamCost={teamCost} />}
          {task && hasMarks(card, task, review) && <CardMarks card={card} task={task} review={review} />}
        </>
      )}
    </PlainButton>
  );
  return (
    <div
      style={{ ...tone, ...(chat && { "--card-tools": "3rem" }), width, height }}
      className={cx(
        "relative flex flex-col overflow-hidden rounded-lg border border-s-4",
        calm
          ? "border-[color-mix(in_oklab,var(--chat)_15%,var(--color-line))] border-s-[color-mix(in_oklab,var(--chat)_60%,var(--color-line))]"
          : "border-[color-mix(in_oklab,var(--chat)_40%,var(--color-line))] border-s-[var(--chat)]",
        waits ? "border-waiting border-s-waiting bg-[color-mix(in_oklab,var(--color-waiting)_16%,var(--color-bg))]" : stalled ? "border-waiting border-s-waiting bg-bg" : "bg-bg",
        selected && "outline-primary outline-2",
      )}
    >
      <Handle id="top" type="source" position={Position.Top} isConnectable={false} className="opacity-0" />
      <Handle id="bottom" type="source" position={Position.Bottom} isConnectable={false} className="opacity-0" />
      <Handle id="stem" type="source" position={Position.Bottom} isConnectable={false} className="opacity-0" style={{ left: 12 }} />
      <Handle id="left" type="source" position={Position.Left} isConnectable={false} className="opacity-0" />
      <Handle id="right" type="source" position={Position.Right} isConnectable={false} className="opacity-0" />
      {movable && task ? <TaskMenu task={task}>{face}</TaskMenu> : face}
      {chat?.open && task && <CardChat task={task} name={label} beside={chat.beside} />}
      {chat && <CardChatButton open={chat.open} name={label} onToggle={chat.toggle} />}
      {link && cloneElement(link, {
        className: cx("nodrag text-muted-fg hover:text-fg pointer-events-auto absolute end-2", chat?.open ? "top-2.5" : "bottom-2"),
        title: t("comms.open", { name: label }),
      }, <><SquareArrowOutUpRightIcon aria-hidden className="size-3.5" /><span className="sr-only">{t("comms.open", { name: label })}</span></>)}
      {waits && !chat?.open && (
        // Fora do botão do cartão: um botão não pode ficar dentro do outro.
        <Button onClick={onSelect} className="nodrag border-waiting pointer-events-auto absolute end-2 h-7 px-2 text-xs" style={{ top: narrow ? 56 : 72 }}>
          {t("comms.flow.answer")}
        </Button>
      )}
      {chat?.open && <ResizeGrip corner="bottom-right" size={chat.size} label={t("live.chat.resize", { name: label })} onResize={chat.resize} onReset={chat.reset} />}
    </div>
  );
}

// O cartão só depende do conteúdo dele. O React Flow também passa a posição, que muda a cada passo ao arrastar.
export const nodeTypes = { agent: memo(AgentCard, (before, after) => before.data === after.data) };

type TalkEdge = Edge<{ from?: string; to?: string; open?: string; title?: string; route?: Route }, "talk">;

/** Uma linha pelo caminho que desvia dos cartões: a conversa de lado e, no canvas do Ao vivo, a da árvore e a da revisão que passariam por um deles. */
function TalkLine({ id, data, label, labelStyle, labelBgStyle, labelBgPadding, style, markerStart, markerEnd, interactionWidth }: EdgeProps<TalkEdge>) {
  return (
    <g>
      {data!.title && <title>{data!.title}</title>}
      <BaseEdge id={id} path={data!.route!.path} label={label} labelX={data!.route!.label.x} labelY={data!.route!.label.y}
        {...{ labelStyle, labelBgStyle, labelBgPadding, style, markerStart, markerEnd, interactionWidth }} />
    </g>
  );
}

export const edgeTypes = { talk: TalkLine };

/** Mais filhos sem ninguém embaixo do que isto dobram em duas fileiras, para o organograma não encolher até sumir. */
const WRAP = 5;

/**
 * Onde fica cada cartão: as folhas lado a lado e cada pai no meio dos seus. `grow` diz quanto um cartão passa do tamanho comum
 * (o mini chat aberto no Ao vivo): os vizinhos se afastam e quem está embaixo dele desce.
 */
export function chartPositions(cards: CommsFlowCard[], grow: Grow = sameSize): Map<string, { x: number; y: number }> {
  const at = new Map<string, { x: number; y: number }>();
  const under = (key: string) => cards.filter((card) => card.parent === key);
  const wide = (card: CommsFlowCard) => CARD + grow(card.key).w;
  // A linha do usuário é mais baixa que as outras.
  const lift = cards[0] && isUser(cards[0]) ? HEIGHT - USER_HEIGHT : 0;
  const rowY = (depth: number) => depth * ROW - (depth > 0 ? lift : 0);
  const gap = COLUMN - CARD;
  // Onde o próximo cartão pode começar.
  let next = 0;
  /** Põe o cartão e os de baixo; `push` é o quanto quem está acima cresceu. Devolve as bordas do cartão. */
  const place = (card: CommsFlowCard, push: number): [left: number, right: number] => {
    const start = next;
    const width = wide(card);
    const all = under(card.key);
    const leaves = all.filter((child) => under(child.key).length === 0);
    const wrapped = leaves.length > WRAP ? leaves : [];
    const below = push + grow(card.key).h;
    const first = at.size;
    const edges = all.filter((child) => !wrapped.includes(child)).map((child) => place(child, below));
    if (wrapped.length) {
      const row = Math.ceil(wrapped.length / 2);
      const [top, bottom] = [wrapped.slice(0, row), wrapped.slice(row)];
      const drop = ROW + Math.max(...top.map((child) => grow(child.key).h));
      const half = (i: number) => (bottom[i] ? wide(bottom[i]) / 2 : 0);
      const put = (child: CommsFlowCard, x: number, y: number) => {
        at.set(child.key, { x, y });
        edges.push([x, x + wide(child)]);
        next = Math.max(next, x + wide(child) + gap);
      };
      // A segunda fileira fica no vão entre os cartões da primeira: a linha dela desce por ali.
      let middle = 0;
      top.forEach((child, i) => {
        const y = rowY(child.depth) + below;
        const x = i === 0 ? Math.max(next, next + half(0) - wide(child) - gap / 2)
          : middle + Math.max(gap / 2, half(i) && half(i - 1) + half(i) + gap / 2 - wide(child));
        put(child, x, y);
        middle = x + wide(child) + gap / 2;
        if (bottom[i]) put(bottom[i], middle - half(i), y + drop);
      });
      next = Math.max(next, middle + gap / 2 + COLUMN / 2);
    }
    let x = edges.length ? (Math.min(...edges.map(([left]) => left)) + Math.max(...edges.map(([, right]) => right)) - width) / 2 : start;
    // Mais largo que todos os de baixo: eles vão para o meio dele, sem invadir o vizinho da esquerda.
    if (x < start) {
      const shift = start - x;
      for (const [key, spot] of [...at].slice(first)) at.set(key, { ...spot, x: spot.x + shift });
      x = start;
      next += shift;
    }
    next = Math.max(next, x + width + gap);
    at.set(card.key, { x, y: rowY(card.depth) + push });
    return [x, x + width];
  };
  cards.filter((card) => card.parent === null).forEach((card) => place(card, 0));
  return at;
}

function indentPositions(cards: CommsFlowCard[], marks: (card: CommsFlowCard) => boolean) {
  const at = new Map<string, { x: number; y: number }>();
  let y = 0;
  for (const card of cards) {
    at.set(card.key, { x: card.depth * INDENT, y });
    y += heightOf(card, true) + (marks(card) ? MARKS_HEIGHT : 0) + GAP;
  }
  return { at, height: y };
}

/** A última revisão do trabalho de `card`. */
const lastReview = (reviews: CommsReview[], card: CommsFlowCard) =>
  (card.node?.kind === "task" && reviews.findLast((review) => card.node?.kind === "task" && review.task === card.node.id)) || null;

/** O custo de quem delegou somado ao de todos embaixo dele; `null` em quem não delegou. */
function teamCost(cards: CommsFlowCard[], card: CommsFlowCard, taskOf: (card: CommsFlowCard) => Task | null, mode: CostDisplay): string | null {
  const under = (key: string): CommsFlowCard[] => cards.filter((other) => other.parent === key).flatMap((child) => [child, ...under(child.key)]);
  const team = under(card.key);
  if (team.length === 0) return null;
  const parts = [card, ...team].flatMap((member) => member.folded ?? taskOf(member) ?? []).map(taskParts);
  const sum = (values: (number | null | undefined)[]) => values.every((v) => v == null) ? null : values.reduce<number>((total, v) => total + (v ?? 0), 0);
  return costText({ spent: sum(parts.map((p) => p.spent)), api: sum(parts.map((p) => p.api)), estimated: parts.some((p) => p.estimated) }, mode);
}

/** O que está aberto: um agent ou a conversa entre dois. */
export type Selection = { a: string; b?: string } | null;

interface FlowInput extends ReturnType<typeof commsFlow> {
  names: LaneNames;
  reviews: CommsReview[];
  selection: Selection;
  onSelect: (selection: Selection) => void;
}

/** As pontas das linhas de um cartão: as mesmas do `AgentCard`. */
const handlesOf = ({ width, height }: { width: number; height: number }): NodeHandle[] => ([
  ["top", Position.Top, width / 2, 0], ["bottom", Position.Bottom, width / 2, height], ["stem", Position.Bottom, 12, height], ["left", Position.Left, 0, height / 2], ["right", Position.Right, width, height / 2],
] as const).map(([id, position, x, y]) => ({ id, type: "source", position, x, y, width: 0, height: 0 }));

/** Os cartões e as linhas do React Flow, com cada cartão na posição de `at`. */
export function flowElements({ cards, talks, names, reviews, selection, onSelect, narrow, width, at, movable, byState = false, avoid, stalled, chatOf, grow = sameSize, mode, t }: FlowInput & {
  narrow: boolean;
  width: number;
  at: ReadonlyMap<string, { x: number; y: number }>;
  movable: boolean;
  /** No Ao vivo a cor diz o estado; no Fluxo, quem é o participante, como nas mensagens e nas Raias. */
  byState?: boolean;
  /** O que mais há no desenho e as conversas de lado não podem cobrir. */
  avoid?: readonly Box[];
  stalled?: (task: Task) => boolean;
  /** O mini chat de cada tarefa, no canvas do Ao vivo, e quanto os cartões crescem com ele. */
  chatOf?: (task: Task) => CardChatState;
  grow?: Grow;
  mode: CostDisplay;
  t: TFunction;
}): { nodes: CardNode[]; edges: Edge[] } {
  const taskOf = (card: CommsFlowCard) => card.node && names.task(card.node);
  const marked = (card: CommsFlowCard) => hasMarks(card, taskOf(card), lastReview(reviews, card));
  const deepest = Math.max(0, ...cards.map((card) => card.depth));
  const cardWidth = narrow ? Math.max(200, width - deepest * INDENT - (talks.length || reviews.length ? MARGIN : 2)) : CARD;
  const labels = laneLabels(cards, names, t);
  const nodes: CardNode[] = cards.map((card, i): CardNode => {
    const agent = card.node && names.agent(card.node);
    const task = taskOf(card);
    const state = stateOf(card, task);
    const size = { width: cardWidth + grow(card.key).w, height: heightOf(card, narrow) + (narrow && marked(card) ? MARKS_HEIGHT : 0) + grow(card.key).h };
    return {
      id: card.key,
      type: "agent",
      position: at.get(card.key)!,
      initialWidth: size.width,
      initialHeight: size.height,
      // O tamanho já é conhecido: sem isto, o React Flow mede o cartão de novo a cada passo do arraste e some com as linhas até acabar.
      ...(movable && { measured: size, handles: handlesOf(size) }),
      draggable: movable,
      selectable: false,
      data: {
        card, label: labels[i]!,
        link: card.node && !sameNode(card.node, names.current) ? names.link(card.node) : null, narrow, movable, ...size,
        tone: byState ? { "--chat": state ? STATUS_COLOR[state] : "var(--color-muted-fg)" } as CSSProperties : laneColor(card),
        calm: byState && (!state || isSettled(state)),
        stalled: !!stalled && !!taskOf(card) && stalled(taskOf(card)!),
        teamCost: isUser(card) ? null : teamCost(cards, card, taskOf, mode),
        review: lastReview(reviews, card),
        chat: (task && chatOf?.(task)) || null,
        cli: agent ? AGENT_SHORT_LABEL[agent] : null,
        task: card.node && names.task(card.node),
        selected: selection?.a === card.key || selection?.b === card.key,
        onSelect: () => onSelect(selection?.a === card.key && !selection.b ? null : { a: card.key }),
      },
    };
  });
  const talkText = ({ messages }: { messages: AgentMessage[] }) => t("comms.treeMessages", { count: messages.length });
  const boxes = new Map<string, Box>(cards.map((card) => [card.key, { ...at.get(card.key)!, width: CARD + grow(card.key).w, height: heightOf(card, false) + grow(card.key).h }]));
  const latest = reviews.flatMap((review) => {
    const [source, target] = [review.reviewer, review.task].map((id) => cards.find((card) => card.node?.kind === "task" && card.node.id === id));
    // A de uma versão antiga já não diz nada: vale a última de cada trabalho.
    return source && target && lastReview(reviews, target) === review ? [{ review, source, target }] : [];
  });
  // Onde o cartão se arrasta e cresce, a linha da árvore ou da revisão que passaria por um deles também vai pelos vãos.
  const blocked = (from: string, to: string, targetPosition: Position, options: { stepPosition?: number; offset?: number }) => {
    const [a, b] = [boxes.get(from)!, boxes.get(to)!];
    const [path] = getSmoothStepPath({
      sourceX: a.x + a.width / 2, sourceY: a.y + a.height, sourcePosition: Position.Bottom,
      targetX: b.x + b.width / 2, targetY: targetPosition === Position.Top ? b.y : b.y + b.height, targetPosition, borderRadius: 0, ...options,
    });
    return crosses(pointsOf(path), boxes.values());
  };
  const step = (card: CommsFlowCard) => Math.min(0.5, 47 / (boxes.get(card.key)!.y - boxes.get(card.parent!)!.y - boxes.get(card.parent!)!.height));
  const bent = narrow || !movable ? [] : [
    ...cards.filter((card) => card.parent !== null && blocked(card.parent, card.key, Position.Top, { stepPosition: step(card) }))
      .map((card) => ({ id: `tree:${card.key}`, from: card.parent!, to: card.key, label: 0, middle: true })),
    ...latest.filter(({ source, target }) => blocked(source.key, target.key, Position.Bottom, { offset: REVIEW_OFFSET }))
      .map(({ review, source, target }) => ({ id: `review:${source.key}`, from: source.key, to: target.key, label: reviewText(review, t).length * 6 + 14, middle: true })),
  ];
  // No painel estreito as linhas passam pela margem da direita, onde não há cartão.
  const routes = narrow ? [] : routeEdges(
    boxes, [...talks.map((talk) => ({ from: talk.from, to: talk.to, label: talkText(talk).length * 6 + 14 })), ...bent.map(({ id: _, ...pair }) => pair)], avoid,
    // A descida de cada um que delegou.
    cards.filter((card) => cards.some((other) => other.parent === card.key))
      .map(({ key }) => boxes.get(key)!).map(({ x, y, width, height }) => ({ x: x + width / 2 - 1, y: y + height, width: 2, height: 47 })),
  );
  const bends = new Map(bent.map(({ id }, i) => [id, { type: "talk", data: { route: routes[talks.length + i]! } }]));
  const edges: Edge[] = [
    ...cards.filter((card) => card.parent !== null).map((card): Edge => {
      const task = taskOf(card);
      const status = task?.status;
      const stroke = task && needsUser(task) ? "var(--color-waiting)" : status === "running" ? "var(--color-running)" : status === "failed" ? "var(--color-failed)" : NEUTRAL_LINE;
      return {
        id: `tree:${card.key}`, source: card.parent!, target: card.key, type: "smoothstep",
        sourceHandle: narrow ? "stem" : "bottom", targetHandle: narrow ? "left" : "top",
        // O trecho deitado fica logo abaixo do pai, na mesma altura para as duas fileiras.
        ...(!narrow && { pathOptions: { borderRadius: 8, stepPosition: step(card) } }),
        ...bends.get(`tree:${card.key}`),
        style: { stroke, strokeWidth: 1.5 },
        markerEnd: { type: MarkerType.ArrowClosed, color: stroke },
      };
    }),
    ...latest.map(({ review, source, target }): Edge => {
      const bend = bends.get(`review:${source.key}`);
      const stroke = review.approved ? "var(--color-completed)" : "var(--color-failed)";
      return {
        id: `review:${source.key}`, source: source.key, target: target.key, type: bend?.type ?? "smoothstep", data: { from: source.key, ...bend?.data },
        sourceHandle: narrow ? "right" : "bottom", targetHandle: narrow ? "right" : "bottom",
        label: narrow ? (review.approved ? "✓" : count(review.findings)) : reviewText(review, t),
        labelStyle: { fill: stroke, fontSize: 11 }, labelBgStyle: { fill: "var(--color-bg)" }, labelBgPadding: [5, 3],
        interactionWidth: 24,
        style: { stroke, strokeWidth: 1.5, strokeDasharray: "2 3", cursor: "pointer" },
        markerEnd: { type: MarkerType.ArrowClosed, color: stroke },
        ...{ pathOptions: { offset: narrow ? 12 : REVIEW_OFFSET, borderRadius: 8 } },
      };
    }),
    ...talks.map(({ from, to, messages }, i): Edge => {
      const stroke = byState ? TALK_LINE : laneColor(cards.find((card) => card.key === from)!)["--chat" as keyof CSSProperties] as string;
      const both = new Set(messages.map(senderKey)).size > 1;
      const last = messages.at(-1);
      const name = (key: string) => labels[cards.findIndex((card) => card.key === key)]!;
      const arrow = { type: MarkerType.ArrowClosed, color: stroke };
      const title = `${name(from)} ${both ? "↔" : "→"} ${name(to)}: ${talkText({ messages })}`;
      return {
        id: `talk:${from}|${to}`, source: from, target: to, type: narrow ? "smoothstep" : "talk",
        // `open`: quem recebeu a última, para a tela que abre uma conversa em vez da troca.
        data: { from, to, open: last ? receiverKey(last) : to, title, route: routes[i] }, ariaLabel: title,
        sourceHandle: narrow ? "right" : "bottom", targetHandle: narrow ? "right" : "bottom",
        label: narrow ? count(messages.length) : talkText({ messages }),
        labelStyle: { fill: "var(--color-fg)", fontSize: 11 },
        labelBgStyle: { fill: "var(--color-bg)" },
        labelBgPadding: [5, 3],
        interactionWidth: 24,
        style: { stroke, strokeWidth: 2, strokeDasharray: "5 4", cursor: "pointer" },
        markerEnd: arrow,
        // Por fora de todos os cartões, inclusive dos mais recuados.
        ...(narrow && { pathOptions: { offset: 20 + (deepest - Math.max(...cards.filter((card) => card.key === from || card.key === to).map((card) => card.depth))) * INDENT, borderRadius: 8 } }),
        ...(both && { markerStart: { ...arrow, orient: "auto-start-reverse" } }),
      };
    }),
  ];
  return { nodes, edges };
}

function Chart({ narrow, width, ...input }: FlowInput & { narrow: boolean; width: number }) {
  const { t } = useTranslation();
  const flow = useReactFlow();
  const mode = useCostDisplay();
  const { cards, names, reviews, onSelect } = input;
  const at = narrow
    ? indentPositions(cards, (card) => hasMarks(card, card.node && names.task(card.node), lastReview(reviews, card))).at : chartPositions(cards);
  const { nodes, edges } = flowElements({ ...input, narrow, width, at, movable: false, mode, t });
  const size = cards.length;
  useEffect(() => {
    const frame = requestAnimationFrame(() => void (narrow ? flow.setViewport({ x: 0, y: 0, zoom: 1 }) : flow.fitView(FIT)));
    // A janela ampliada abre crescendo: enquadra de novo quando ela para.
    const settled = narrow ? undefined : setTimeout(() => void flow.fitView(FIT), 300);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(settled);
    };
  }, [flow, narrow, width, size]);
  return (
    <ReactFlow
      style={THEME} nodes={nodes} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes} connectionMode={ConnectionMode.Loose}
      minZoom={0.2} maxZoom={1.5} nodesConnectable={false} nodesFocusable={false} edgesFocusable={false}
      // No painel, o desenho cabe em tamanho real e a roda do mouse continua rolando a aba.
      panOnDrag={!narrow} zoomOnScroll={!narrow} zoomOnPinch={!narrow} zoomOnDoubleClick={!narrow} preventScrolling={!narrow}
      onEdgeClick={(_, edge) => edge.data && onSelect({ a: edge.data.from as string, b: edge.data.to as string | undefined })}
      aria-label={t("comms.flow")} proOptions={{ hideAttribution: true }}
    >
      {!narrow && (
        <>
          <Background variant={BackgroundVariant.Dots} gap={18} size={1} color="var(--ui-border)" />
          <Panel position="bottom-left" className="flex gap-1">
            {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, () => flow.fitView(FIT)]] as const).map(([key, Icon, act]) => (
              <Button key={key} aria-label={t(`workflows.editor.${key}`)} title={t(`workflows.editor.${key}`)} onClick={() => void act()}>
                <Icon aria-hidden className="size-4" />
              </Button>
            ))}
          </Panel>
        </>
      )}
    </ReactFlow>
  );
}

/** O desenho dos cartões, no tamanho que a área permite: organograma na tela larga e árvore com recuo na estreita. */
export function FlowCanvas({ className, cards, reviews, names, ...chart }: ReturnType<typeof commsFlow> & {
  names: LaneNames;
  reviews: CommsReview[];
  selection: Selection;
  onSelect: (selection: Selection) => void;
  /** A altura no organograma; na árvore com recuo vale a do conteúdo. `fill` ocupa a área toda nos dois. */
  className: string;
  fill?: boolean;
}) {
  const { fill, ...rest } = chart;
  const [area, width] = useElementWidth<HTMLDivElement>(0);
  const narrow = width < NARROW;
  const height = !fill && narrow
    ? indentPositions(cards, (card) => hasMarks(card, card.node && names.task(card.node), lastReview(reviews, card))).height : undefined;
  return (
    <div ref={area} className={cx("min-w-0", fill || !narrow ? cx("border-line rounded-lg border", className) : "")} style={{ height }}>
      {width > 0 && (
        <ReactFlowProvider>
          <Chart {...rest} cards={cards} names={names} reviews={reviews} narrow={narrow} width={width} />
        </ReactFlowProvider>
      )}
    </div>
  );
}

interface FlowProps {
  messages: AgentMessage[];
  root: CommsTreeItem | null;
  names: LaneNames;
  reviews?: CommsReview[];
  /** O fio das mensagens escolhidas, o mesmo da Lista. */
  thread: (messages: AgentMessage[]) => ReactNode;
}

const NO_REVIEWS: CommsReview[] = [];

function FlowView({ messages, root, names, reviews = NO_REVIEWS, thread, expanded }: FlowProps & { expanded: boolean }) {
  const { t } = useTranslation();
  const [selection, setSelection] = useState<Selection>(null);
  const { cards, talks } = useMemo(() => commsFlow(root, messages), [root, messages]);
  const [a, b] = laneLabels(
    [selection?.a, selection?.b].flatMap((key) => cards.find((card) => card.key === key) ?? []), names, t,
  );
  const picking = selection && !selection.b ? cards.find((card) => card.key === selection.a) : null;
  const waiting = picking?.node && names.task(picking.node);
  const picked = selection && (
    <section aria-label={t("comms.flow.detail")} className={cx("border-line flex flex-col gap-2 rounded-lg border p-3", expanded && "w-[26rem] shrink-0 overflow-y-auto")}>
      <div className="flex items-center justify-between gap-2">
        <h4 className="min-w-0 truncate text-sm font-semibold">{b ? `${a} ↔ ${b}` : a}</h4>
        <Button className="text-xs" onClick={() => setSelection(null)}>{t("comms.flow.close")}</Button>
      </div>
      {waiting && needsUser(waiting) && (
        <div className="flex flex-col gap-2">
          {questionsForUser(waiting).map((question) => <AnswerQuestion key={question.number ?? "end"} task={waiting} question={question} />)}
          {waitsForYou(waiting) && <LiveQuestion task={waiting} />}
        </div>
      )}
      {thread(messagesOf(messages, selection.a, selection.b))}
    </section>
  );
  return (
    <div className={cx("flex gap-3", expanded ? "min-h-0 flex-1" : "flex-col")}>
      <FlowCanvas cards={cards} talks={talks} names={names} reviews={reviews} selection={selection} onSelect={setSelection}
        fill={expanded} className={expanded ? "min-h-0 flex-1" : "h-[34rem]"} />
      {picked}
    </div>
  );
}

/**
 * O fluxo da conversa: um cartão por agent com o último pedido e o que ele entregou, ligado a quem o chamou. Linhas
 * tracejadas são conversas de lado (irmãos, ou o usuário direto com uma subtarefa). Clicar abre as mensagens.
 */
export default function CommsFlow(props: FlowProps) {
  const { t } = useTranslation();
  return <CommsExpand title={t("comms.flow")}>{(expanded) => <FlowView {...props} expanded={expanded} />}</CommsExpand>;
}
