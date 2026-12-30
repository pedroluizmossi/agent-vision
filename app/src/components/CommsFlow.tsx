import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Background, BackgroundVariant, ConnectionMode, Handle, MarkerType, Panel, Position, ReactFlow, ReactFlowProvider, useReactFlow,
  type Edge, type Node, type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { CircleXIcon, CornerDownRightIcon, FileCheckIcon, MessageCircleQuestionIcon, MessagesSquareIcon, MinusIcon, PlusIcon, ScanIcon, UserIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { AGENT_SHORT_LABEL, type AgentMessage, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useElementWidth } from "@/hooks/use-element-width";
import { commsFlow, messageLine, messagesOf, USER_KEY, type CommsFlowCard, type CommsTreeItem } from "@/lib/comms";
import { cx } from "@/lib/cx";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { count, duration } from "@/lib/format";
import { CommsExpand } from "./CommsExpand";
import { laneColor, laneLabels, type LaneNames } from "./CommsLanes";
import { PlainButton } from "./PlainButton";
import { StatusDot } from "./StatusBadge";
import { TaskFace } from "./TaskFace";

// Tela larga: organograma de cima para baixo.
const CARD = 248;
const COLUMN = CARD + 28;
const ROW = 236;
// Painel estreito: árvore com recuo, em tamanho real, e a margem à direita para as conversas de lado.
const NARROW = 720;
const INDENT = 26;
const MARGIN = 44;
const HEIGHT = 142;
// No painel os cartões são largos: uma linha para o pedido e outra para a entrega bastam.
const NARROW_HEIGHT = 104;
const USER_HEIGHT = 48;
const GAP = 16;
// Embaixo, o espaço das conversas entre irmãos e dos botões de zoom.
const FIT = { padding: { x: "28px", top: "28px", bottom: "72px" }, maxZoom: 1.1 } as const;
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;

type CardNode = Node<{
  card: CommsFlowCard;
  label: string;
  cli: string | null;
  task: Task | null;
  width: number;
  narrow: boolean;
  selected: boolean;
  onSelect: () => void;
}, "agent">;

const isUser = (card: CommsFlowCard) => card.key === USER_KEY;
const heightOf = (card: CommsFlowCard, narrow: boolean) => (isUser(card) ? USER_HEIGHT : narrow ? NARROW_HEIGHT : HEIGHT);

function CardLine({ message, empty, icon, narrow }: { message: AgentMessage | null; empty: string; icon: ReactNode; narrow: boolean }) {
  const { t } = useTranslation();
  const text = !message ? empty : message.content === "encrypted" ? t("comms.encrypted") : message.body ? messageLine(message.body) : t("comms.missing");
  return (
    <span className="flex min-w-0 items-start gap-1.5 text-xs leading-snug" title={message ? text : undefined}>
      {icon}
      <span className={cx("min-w-0 wrap-anywhere", narrow ? "line-clamp-1" : "line-clamp-2", !message && "text-muted-fg")}>{text}</span>
    </span>
  );
}

/** Quanto tempo a tarefa levou (ou leva, se está rodando) e quanto custou. */
function CardMeta({ task }: { task: Task }) {
  const now = useNow(task.status === "running" ? 1000 : 60_000);
  const price = costText(taskParts(task), useCostDisplay());
  return <span className="text-muted-fg mt-auto truncate text-xs tabular-nums">{[duration(task, now), price].filter(Boolean).join(" · ")}</span>;
}

function AgentCard({ data: { card, label, cli, task, width, narrow, selected, onSelect } }: NodeProps<CardNode>) {
  const { t } = useTranslation();
  const user = isUser(card);
  const question = card.answer?.tag === "question";
  const failed = task?.status === "failed" && !!card.answer;
  const Answer = failed ? CircleXIcon : question ? MessageCircleQuestionIcon : FileCheckIcon;
  return (
    <div
      style={{ ...laneColor(card), width, height: heightOf(card, narrow) }}
      className={cx("bg-bg overflow-hidden rounded-lg border border-s-4 border-[color-mix(in_oklab,var(--chat)_40%,var(--color-line))] border-s-[var(--chat)]", selected && "outline-primary outline-2")}
    >
      <Handle id="top" type="source" position={Position.Top} isConnectable={false} className="opacity-0" />
      <Handle id="bottom" type="source" position={Position.Bottom} isConnectable={false} className="opacity-0" />
      <Handle id="stem" type="source" position={Position.Bottom} isConnectable={false} className="opacity-0" style={{ left: 12 }} />
      <Handle id="left" type="source" position={Position.Left} isConnectable={false} className="opacity-0" />
      <Handle id="right" type="source" position={Position.Right} isConnectable={false} className="opacity-0" />
      <PlainButton
        aria-pressed={selected}
        onClick={onSelect}
        className="nodrag pointer-events-auto flex h-full w-full cursor-pointer flex-col gap-1.5 px-3 py-2 text-start"
      >
        <span className="flex w-full min-w-0 items-center gap-2">
          {user ? <UserIcon aria-hidden className="size-5 shrink-0 text-[var(--chat)]" /> : task && <TaskFace task={task} size="xs" metadata />}
          <strong className="min-w-0 truncate text-sm font-semibold">{label}</strong>
          {cli && <span className="text-muted-fg shrink-0 text-xs">{cli}</span>}
          <span className="ms-auto flex shrink-0 items-center gap-2">
            <span className="text-muted-fg inline-flex items-center gap-1 text-xs tabular-nums" title={t("comms.treeMessages", { count: card.count })}>
              <MessagesSquareIcon aria-hidden className="size-3" />{count(card.count)}
            </span>
            {task && <StatusDot status={task.status} />}
          </span>
        </span>
        {!user && (
          <>
            <CardLine narrow={narrow} message={card.ask} empty={t("comms.flow.noAsk")} icon={<CornerDownRightIcon aria-hidden className="text-muted-fg mt-px size-3.5 shrink-0" />} />
            <CardLine
              narrow={narrow}
              message={card.answer}
              empty={t("comms.flow.noAnswer")}
              icon={<Answer aria-hidden className={cx("mt-px size-3.5 shrink-0", !card.answer ? "text-muted-fg" : failed ? "text-failed" : question ? "text-waiting" : "text-completed")} />}
            />
            {task && <CardMeta task={task} />}
          </>
        )}
      </PlainButton>
    </div>
  );
}

const nodeTypes = { agent: AgentCard };

/** Mais filhos sem ninguém embaixo do que isto dobram em duas fileiras, para o organograma não encolher até sumir. */
const WRAP = 5;

/** Onde fica cada cartão: as folhas lado a lado e cada pai no meio dos seus. */
export function chartPositions(cards: CommsFlowCard[]): Map<string, { x: number; y: number }> {
  const at = new Map<string, { x: number; y: number }>();
  const under = (key: string) => cards.filter((card) => card.parent === key);
  // A linha do usuário é mais baixa que as outras.
  const lift = cards[0] && isUser(cards[0]) ? HEIGHT - USER_HEIGHT : 0;
  const rowY = (depth: number) => depth * ROW - (depth > 0 ? lift : 0);
  let next = 0;
  const place = (card: CommsFlowCard): number => {
    const all = under(card.key);
    const leaves = all.filter((child) => under(child.key).length === 0);
    const wrapped = leaves.length > WRAP ? leaves : [];
    const xs = all.filter((child) => !wrapped.includes(child)).map(place);
    if (wrapped.length) {
      const row = Math.ceil(wrapped.length / 2);
      wrapped.forEach((child, i) => {
        // A segunda fileira fica meia coluna ao lado: a linha dela desce pelo vão entre os cartões da primeira.
        const x = COLUMN * (next + (i < row ? i : i - row + 0.5));
        at.set(child.key, { x, y: rowY(child.depth) + (i < row ? 0 : ROW) });
        xs.push(x);
      });
      next += row + 0.5;
    }
    const x = xs.length ? (Math.min(...xs) + Math.max(...xs)) / 2 : COLUMN * next++;
    at.set(card.key, { x, y: rowY(card.depth) });
    return x;
  };
  cards.filter((card) => card.parent === null).forEach(place);
  return at;
}

function indentPositions(cards: CommsFlowCard[]) {
  const at = new Map<string, { x: number; y: number }>();
  let y = 0;
  for (const card of cards) {
    at.set(card.key, { x: card.depth * INDENT, y });
    y += heightOf(card, true) + GAP;
  }
  return { at, height: y };
}

/** O que está aberto: um agent ou a conversa entre dois. */
type Selection = { a: string; b?: string } | null;

function Chart({ cards, talks, names, narrow, width, selection, onSelect }: ReturnType<typeof commsFlow> & {
  names: LaneNames;
  narrow: boolean;
  width: number;
  selection: Selection;
  onSelect: (selection: Selection) => void;
}) {
  const { t } = useTranslation();
  const flow = useReactFlow();
  const at = useMemo(() => (narrow ? indentPositions(cards).at : chartPositions(cards)), [cards, narrow]);
  const deepest = Math.max(0, ...cards.map((card) => card.depth));
  const cardWidth = narrow ? Math.max(200, width - deepest * INDENT - (talks.length ? MARGIN : 2)) : CARD;
  const labels = laneLabels(cards, names, t);
  const nodes: CardNode[] = cards.map((card, i) => {
    const agent = card.node && names.agent(card.node);
    return {
      id: card.key,
      type: "agent",
      position: at.get(card.key)!,
      initialWidth: cardWidth,
      initialHeight: heightOf(card, narrow),
      draggable: false,
      selectable: false,
      data: {
        card, label: labels[i]!, width: cardWidth, narrow,
        cli: agent ? AGENT_SHORT_LABEL[agent] : null,
        task: card.node && names.task(card.node),
        selected: selection?.a === card.key || selection?.b === card.key,
        onSelect: () => onSelect(selection?.a === card.key && !selection.b ? null : { a: card.key }),
      },
    };
  });
  const edges: Edge[] = [
    ...cards.filter((card) => card.parent !== null).map((card): Edge => {
      const status = card.node && names.task(card.node)?.status;
      const stroke = status === "running" ? "var(--color-running)" : status === "failed" ? "var(--color-failed)" : "color-mix(in oklab, var(--color-fg) 35%, var(--color-line))";
      return {
        id: `tree:${card.key}`, source: card.parent!, target: card.key, type: "smoothstep",
        sourceHandle: narrow ? "stem" : "bottom", targetHandle: narrow ? "left" : "top",
        // O trecho deitado fica logo abaixo do pai, na mesma altura para as duas fileiras.
        ...(!narrow && { pathOptions: { borderRadius: 8, stepPosition: Math.min(0.5, 47 / (at.get(card.key)!.y - at.get(card.parent!)!.y - heightOf(cards.find((other) => other.key === card.parent)!, false))) } }),
        style: { stroke, strokeWidth: 1.5 },
        markerEnd: { type: MarkerType.ArrowClosed, color: stroke },
      };
    }),
    ...talks.map(({ from, to, messages }): Edge => {
      const stroke = laneColor(cards.find((card) => card.key === from)!)["--chat" as keyof CSSProperties] as string;
      const both = new Set(messages.map((m) => m.from && JSON.stringify(m.from))).size > 1;
      const arrow = { type: MarkerType.ArrowClosed, color: stroke };
      // De lado no painel; no organograma, por baixo dos dois, ou direto do usuário para o topo do cartão.
      const user = from === USER_KEY || to === USER_KEY;
      return {
        id: `talk:${from}|${to}`, source: from, target: to, type: narrow || !user ? "smoothstep" : "default", data: { from, to },
        sourceHandle: narrow ? "right" : from === USER_KEY ? "right" : user ? "top" : "bottom",
        targetHandle: narrow ? "right" : to === USER_KEY ? "right" : user ? "top" : "bottom",
        label: narrow ? count(messages.length) : t("comms.treeMessages", { count: messages.length }),
        labelStyle: { fill: "var(--color-fg)", fontSize: 11 },
        labelBgStyle: { fill: "var(--color-bg)" },
        labelBgPadding: [5, 3],
        interactionWidth: 24,
        style: { stroke, strokeWidth: 2, strokeDasharray: "5 4", cursor: "pointer" },
        markerEnd: arrow,
        ...((narrow || !user) && { pathOptions: { offset: narrow ? 20 : 28, borderRadius: 8 } }),
        ...(both && { markerStart: { ...arrow, orient: "auto-start-reverse" } }),
      };
    }),
  ];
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
      style={THEME} nodes={nodes} edges={edges} nodeTypes={nodeTypes} connectionMode={ConnectionMode.Loose}
      minZoom={0.2} maxZoom={1.5} nodesConnectable={false} nodesFocusable={false} edgesFocusable={false}
      // No painel, o desenho cabe em tamanho real e a roda do mouse continua rolando a aba.
      panOnDrag={!narrow} zoomOnScroll={!narrow} zoomOnPinch={!narrow} zoomOnDoubleClick={!narrow} preventScrolling={!narrow}
      onEdgeClick={(_, edge) => edge.data && onSelect({ a: edge.data.from as string, b: edge.data.to as string })}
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

interface FlowProps {
  messages: AgentMessage[];
  root: CommsTreeItem | null;
  names: LaneNames;
  /** O fio das mensagens escolhidas, o mesmo da Lista. */
  thread: (messages: AgentMessage[]) => ReactNode;
}

function FlowView({ messages, root, names, thread, expanded }: FlowProps & { expanded: boolean }) {
  const { t } = useTranslation();
  const [area, width] = useElementWidth<HTMLDivElement>(0);
  const [selection, setSelection] = useState<Selection>(null);
  const { cards, talks } = useMemo(() => commsFlow(root, messages), [root, messages]);
  const narrow = width < NARROW;
  const [a, b] = laneLabels(
    [selection?.a, selection?.b].flatMap((key) => cards.find((card) => card.key === key) ?? []), names, t,
  );
  const picked = selection && (
    <section aria-label={t("comms.flow.detail")} className={cx("border-line flex flex-col gap-2 rounded-lg border p-3", expanded && "w-[26rem] shrink-0 overflow-y-auto")}>
      <div className="flex items-center justify-between gap-2">
        <h4 className="min-w-0 truncate text-sm font-semibold">{b ? `${a} ↔ ${b}` : a}</h4>
        <Button className="text-xs" onClick={() => setSelection(null)}>{t("comms.flow.close")}</Button>
      </div>
      {thread(messagesOf(messages, selection.a, selection.b))}
    </section>
  );
  return (
    <div className={cx("flex gap-3", expanded ? "min-h-0 flex-1" : "flex-col")}>
      <div
        ref={area}
        className={cx("min-w-0", expanded ? "border-line min-h-0 flex-1 rounded-lg border" : narrow ? "" : "border-line h-[34rem] rounded-lg border")}
        style={!expanded && narrow ? { height: indentPositions(cards).height } : undefined}
      >
        {width > 0 && (
          <ReactFlowProvider>
            <Chart cards={cards} talks={talks} names={names} narrow={narrow} width={width} selection={selection} onSelect={setSelection} />
          </ReactFlowProvider>
        )}
      </div>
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
