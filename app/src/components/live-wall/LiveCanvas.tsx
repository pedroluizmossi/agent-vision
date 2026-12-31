import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import {
  Background, BackgroundVariant, ConnectionMode, MiniMap, Panel, ReactFlow, ReactFlowProvider, useReactFlow,
  type FitViewOptions, type Node, type NodeProps, type OnNodesChange,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { LayoutGridIcon, MinusIcon, PlusIcon, ScanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { isSettled, type ActiveSession, type NodeRef, type Task } from "@/api";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { conversationRoute } from "@/lib/chats";
import { nodeKey, participantColor, useCommsTrees, USER_KEY, type CommsFlowCard } from "@/lib/comms";
import { useCostDisplay } from "@/lib/cost";
import { canvasPositions, DONE_KEY, liveFlow, type LiveHelper, type LiveTeam } from "@/lib/live-board";
import { cardHeight, columnPositions, fieldRows, sidePositions, stateColumns, teamColumns, type Arrange, type CardState } from "@/lib/live-view";
import { taskName } from "@/lib/task-name";
import { sessionNow } from "./session-now";
import { CARD, chartPositions, COLUMN, edgeTypes, flowElements, lookHeight, nodeTypes as cardTypes, ROW_GAP } from "../CommsFlow";
import { laneColor, type LaneNames } from "../CommsLanes";
import { STATUS_COLOR } from "../StatusBadge";
import { needsUser } from "../WaitReason";
import { useLiveView } from "./use-live-view";
import { ViewControls } from "./ViewControls";

const NOBODY: NodeRef = { kind: "task", id: "" };
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;
// O primeiro enquadramento não encolhe até sumir: o que não couber fica fora da vista, e o minimapa mostra.
const FIRST_FIT = { padding: { x: "40px", top: "88px", bottom: "72px" }, minZoom: 0.65, maxZoom: 1 } as const;
const FIT = { ...FIRST_FIT, minZoom: 0.1 } as const;

/** Entre um nível e o seguinte, no arranjo para o lado. */
const SIDE_COLUMN = CARD + 72;
const LINKS = { down: "down", right: "right", team: "stem", state: "none" } as const;
type Moves = Record<string, { x: number; y: number }>;
const STILL: Moves = {};

/** A coluna de um cartão no arranjo por estado. */
function cardState(card: CommsFlowCard, task: Task | null): CardState {
  if (!task) return card.live?.active ? "running" : card.note ? "done" : "idle";
  if (needsUser(task) || task.status === "blocked" || task.status === "review") return "you";
  return isSettled(task.status) ? "done" : task.status === "running" || task.status === "waiting" ? task.status : "queued";
}

/** Quanto cada cartão foi arrastado, em cada arranjo. No por estado quem decide o lugar é o estado, e ninguém se arrasta. */
function useMoves(arrange: Arrange): [Moves, (next: Moves) => void] {
  const [down, setDown] = usePersistentState<Moves>("av.live.moved", {}, 300);
  const [others, setOthers] = usePersistentState<Partial<Record<Arrange, Moves>>>("av.live.movedBy", {}, 300);
  if (arrange === "state") return [STILL, () => {}];
  return arrange === "down" ? [down, setDown] : [others[arrange] ?? STILL, (next) => setOthers({ ...others, [arrange]: next })];
}

type LabelNode = Node<{ text: string }, "label">;
const Label = ({ data }: NodeProps<LabelNode>) => <h2 className="text-muted-fg w-66 truncate text-sm font-semibold">{data.text}</h2>;
const nodeTypes = { ...cardTypes, label: Label };

export interface LiveCanvasProps {
  teams: LiveTeam[];
  sessions: ActiveSession[];
  finished: Task[];
  opened: { kind: "task" | "session"; id: string } | null;
  onOpen: (opened: { kind: "task" | "session"; id: string }) => void;
  /** O agent a trazer para o meio da vista; `n` muda a cada pedido. */
  focus: { id: string; n: number } | null;
  /** Há um painel por cima, à esquerda: o primeiro enquadramento desvia dele. */
  covered: boolean;
  helpers: LiveHelper[];
  helperLink: (helper: LiveHelper) => ReactElement<{ className?: string; title?: string; children?: ReactNode }>;
  onHelper: (helper: LiveHelper) => void;
  stalled: (task: Task) => boolean;
}

const sessionKey = (session: Pick<ActiveSession, "agent" | "id">) => nodeKey({ kind: "session", agent: session.agent, id: session.id });

function Canvas({ teams, sessions, finished, opened, onOpen, focus, covered, helpers, helperLink, onHelper, stalled }: LiveCanvasProps) {
  const { t } = useTranslation();
  const flow = useReactFlow();
  const mode = useCostDisplay();
  // As equipes com os terminados à vista.
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(() => new Set());
  const look = useLiveView();
  const { view } = look;
  const { arrange } = view;
  // Os de baixo somam o de quem está em cima, e a equipe anda junta.
  const [moved, setMoved] = useMoves(arrange);
  const trees = useCommsTrees([...teams.map(({ root }) => root.id), ...finished.map((task) => task.id)]);
  const { cards, talks, reviews, zone } = useMemo(() => {
    const blank: Omit<CommsFlowCard, "key"> = { node: null, name: null, parent: null, depth: 1, count: 0, rounds: 0, ask: null, answer: null };
    const terminals = sessions.map((session): CommsFlowCard => ({
      ...blank, key: sessionKey(session), node: { kind: "session", agent: session.agent, id: session.id }, name: session.title || t("session.untitled"), parent: USER_KEY,
      live: {
        text: sessionNow(session, t), at: session.last_event_at, active: session.phase === "running" || session.phase === "background",
        source: session.desktop ? "Claude Desktop" : t("live.badgeSession"),
      },
    }));
    const zone = (view.finished ? finished : []).map((task): CommsFlowCard => ({ ...blank, key: `task:${task.id}`, node: { kind: "task", id: task.id }, name: taskName(task), depth: 0 }));
    const main = liveFlow(teams, new Map(Object.entries(trees)), {
      open: unfolded,
      label: (done, failed) => [done > 0 && t("live.board.done", { count: done }), failed > 0 && t("live.board.failed", { count: failed })].filter(Boolean).join(" · "),
    }, [...terminals, ...zone]);
    const known = new Set([...main.cards, ...terminals].map((card) => card.key));
    const subs = helpers.filter((helper) => known.has(helper.parent)).map((helper): CommsFlowCard => ({
      ...blank, key: helper.key, node: { kind: "session", agent: helper.agent, id: helper.id }, name: helper.title ?? t("session.untitled"), parent: helper.parent, depth: 3,
      live: { text: helper.text ?? t("live.noLines"), at: helper.at, active: helper.active, source: t("comms.kind.subagent") },
    }));
    return { ...main, cards: [...main.cards, ...terminals, ...subs], zone };
  }, [teams, trees, unfolded, sessions, helpers, finished, view.finished, t]);

  const names = useMemo<LaneNames>(() => {
    const tasks = new Map([...teams.flatMap(({ root, members }) => [root, ...members.map(({ task }) => task)]), ...finished].map((task) => [task.id, task]));
    const byHelper = new Map(helpers.map((helper) => [helper.id, helper]));
    const task = (node: NodeRef) => (node.kind === "task" ? tasks.get(node.id) ?? null : null);
    return {
      current: NOBODY,
      title: () => null,
      task,
      agent: (node) => (node.kind === "session" ? node.agent : task(node)?.agent ?? null),
      link: (node) => node.kind === "session"
        ? (byHelper.has(node.id) ? helperLink(byHelper.get(node.id)!) : <Link to="/sessions/$agent/$sessionId" params={{ agent: node.agent, sessionId: node.id }} />)
        : <Link to={conversationRoute(task(node) ?? { parent_id: null })} params={{ taskId: node.id }} />,
    };
  }, [teams, finished, helpers, helperLink]);

  const rows = useMemo(() => fieldRows(view), [view]);
  const all = useMemo(() => [...cards, ...zone], [cards, zone]);
  const base = useMemo((): { at: ReadonlyMap<string, { x: number; y: number }>; labels: { id: string; text: string; x: number; y: number }[] } => {
    const taskOf = (card: CommsFlowCard) => card.node && names.task(card.node);
    const height = (card: CommsFlowCard) => lookHeight(card, taskOf(card), rows);
    if (arrange === "team" || arrange === "state") {
      const columns = arrange === "team" ? teamColumns(cards, zone) : stateColumns(all, (card) => cardState(card, taskOf(card)));
      const { at, labels } = columnPositions(columns, height, CARD);
      const text = (id: string) => arrange === "state" ? t(`live.look.state.${id}`)
        : id === "solo" ? t("live.look.solo") : id === "finished" ? t("live.board.finished") : cards.find((card) => card.key === id)?.name ?? "";
      return { at, labels: labels.map((label) => ({ ...label, text: text(label.id) })) };
    }
    const tall = cardHeight(rows);
    const { at, label } = canvasPositions(arrange === "right" ? sidePositions(cards, height, SIDE_COLUMN) : chartPositions(cards, tall), zone, COLUMN, tall + ROW_GAP);
    return { at, labels: zone.length > 0 ? [{ id: "finished", text: t("live.board.finished"), ...label }] : [] };
  }, [arrange, all, cards, zone, rows, names, t]);
  const at = useMemo(() => {
    const parents = new Map(all.map((card) => [card.key, card.parent]));
    return new Map(all.filter((card) => base.at.has(card.key)).map((card) => {
      const spot = { ...base.at.get(card.key)! };
      for (let key: string | null = card.key; key; key = parents.get(key) ?? null) {
        spot.x += moved[key]?.x ?? 0;
        spot.y += moved[key]?.y ?? 0;
      }
      return [card.key, spot];
    }));
  }, [all, base, moved]);

  const selected = opened && all.find((card) => card.node?.id === opened.id)?.key;
  const rootOf = (card: CommsFlowCard): CommsFlowCard => {
    const parent = card.parent && card.parent !== USER_KEY ? all.find((other) => other.key === card.parent) : null;
    return parent ? rootOf(parent) : card;
  };
  const links = LINKS[arrange];
  // Nas colunas, a conversa de lado e a revisão cruzariam os cartões das outras.
  const crossing = links === "down" || links === "right";
  const { nodes, edges } = flowElements({
    cards: all, talks: crossing ? talks : [], reviews: crossing ? reviews : [], names,
    look: {
      rows, messages: view.messages, highlight: view.highlight, links, curved: view.lines === "curve", draggable: arrange !== "state",
      color: view.color === "state" ? undefined
        : view.color === "none" ? () => "var(--color-line)"
          : view.color === "team" ? (card) => participantColor(rootOf(card).key)
            : (card) => laneColor(card)["--chat" as keyof CSSProperties] as string,
    }, narrow: false, width: 0, at, movable: true, byState: true,
    avoid: base.labels.map(({ x, y }) => ({ x, y, width: 160, height: 20 })), stalled, mode, t,
    selection: selected ? { a: selected } : null,
    onSelect: (next) => {
      const key = next?.a ?? selected;
      if (key?.startsWith(DONE_KEY)) return setUnfolded(new Set([...unfolded, key.slice(DONE_KEY.length)]));
      const helper = helpers.find((other) => other.key === key);
      if (helper) return onHelper(helper);
      const node = all.find((card) => card.key === key)?.node;
      if (node) onOpen({ kind: node.kind, id: node.id });
    },
  });
  const label = base.labels.map(({ id, text, x, y }): LabelNode =>
    ({ id: `label:${id}`, type: "label", position: { x, y }, data: { text }, draggable: false, selectable: false, initialWidth: CARD, initialHeight: 20 }));

  const move: OnNodesChange<(typeof nodes)[number] | LabelNode> = (changes) => {
    // O que saiu da tela não volta para o mesmo lugar: guardar a posição dele só faria a lista crescer.
    const next = Object.fromEntries(Object.entries(moved).filter(([key]) => at.has(key)));
    let any = false;
    for (const change of changes.getByType("position")) {
      const from = at.get(change.id);
      if (!change.position || !from) continue;
      const old = next[change.id] ?? { x: 0, y: 0 };
      next[change.id] = { x: old.x + change.position.x - from.x, y: old.y + change.position.y - from.y };
      any = true;
    }
    if (any) setMoved(next);
  };

  useEffect(() => {
    const spot = focus && at.get(`task:${focus.id}`);
    if (spot) void flow.setCenter(spot.x + CARD / 2, spot.y + cardHeight(rows) / 2, { zoom: 1, duration: 300 });
    // Só quando alguém pede: a posição muda enquanto se arrasta.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);

  // A conversa ao lado estreita o canvas: se ela cobriu o cartão clicado, a vista anda só o que falta para ele aparecer.
  const area = useRef<HTMLDivElement>(null);
  const [wideRef, wide] = useElementAtLeast<HTMLDivElement>(820, true);
  const [roomyRef, roomy] = useElementAtLeast<HTMLDivElement>(1180, false);
  const measure = useCallback((element: HTMLDivElement) => {
    area.current = element;
    const stop = [wideRef(element), roomyRef(element)];
    return () => stop.forEach((end) => end?.());
  }, [wideRef, roomyRef]);
  useEffect(() => {
    const spot = selected && at.get(selected);
    if (!spot) return;
    const timer = setTimeout(() => {
      const { x, y, zoom } = flow.getViewport();
      const over = x + (spot.x + CARD) * zoom + 24 - (area.current?.clientWidth ?? Infinity);
      if (over > 0) void flow.setViewport({ x: x - over, y, zoom }, { duration: 300 });
    }, 50);
    return () => clearTimeout(timer);
    // Só ao abrir: arrastar o cartão ou o canvas depois é escolha de quem usa.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  // Outro arranjo é outro desenho: a vista de antes mostraria um canto dele.
  const firstFit: FitViewOptions = covered ? { ...FIRST_FIT, padding: { ...FIRST_FIT.padding, x: undefined, left: "430px", right: "40px" } } : FIRST_FIT;
  const arranged = useRef(arrange);
  useEffect(() => {
    if (arranged.current === arrange) return;
    arranged.current = arrange;
    const frame = requestAnimationFrame(() => void flow.fitView({ ...firstFit, duration: 300 }));
    return () => cancelAnimationFrame(frame);
    // Só na troca: depois, andar pelo canvas é de quem usa.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [arrange]);

  return (
    <div ref={measure} className="h-full w-full">
    <ReactFlow
      style={THEME} nodes={[...nodes, ...label]} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes} connectionMode={ConnectionMode.Loose} onNodesChange={move}
      fitView fitViewOptions={firstFit} minZoom={0.1} maxZoom={2} nodeDragThreshold={4}
      nodesConnectable={false} nodesFocusable={false} edgesFocusable={false} deleteKeyCode={null}
      onEdgeClick={(_, edge) => {
        const node = all.find((card) => card.key === (edge.data?.open ?? edge.data?.from))?.node;
        if (node) onOpen({ kind: node.kind, id: node.id });
      }}
      aria-label={t("live.title")} proOptions={{ hideAttribution: true }}
    >
      {view.background === "dots" && <Background variant={BackgroundVariant.Dots} gap={22} size={1.5} color="color-mix(in oklab, var(--color-fg) 22%, transparent)" />}
      {view.background === "grid" && <Background variant={BackgroundVariant.Lines} gap={28} color="color-mix(in oklab, var(--color-fg) 8%, transparent)" />}
      {/* Em pouco espaço, o alto é do título e do que espera o usuário: as vistas descem para cima do minimapa. */}
      <Panel position={wide ? "top-right" : "bottom-right"} style={wide ? undefined : { marginBottom: 138 }}><ViewControls state={look} roomy={roomy} /></Panel>
      <Panel position="bottom-left" className="flex gap-1">
        {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, () => flow.fitView({ ...FIT, duration: 300 })]] as const).map(([key, Icon, act]) => (
          <Button key={key} aria-label={t(`workflows.editor.${key}`)} title={t(`workflows.editor.${key}`)} onClick={() => void act()}><Icon aria-hidden className="size-4" /></Button>
        ))}
        {Object.keys(moved).length > 0 && (
          <Button onClick={() => setMoved({})} className="text-xs"><LayoutGridIcon aria-hidden className="size-4" /> {t("live.board.tidy")}</Button>
        )}
      </Panel>
      <MiniMap
        pannable zoomable position="bottom-right" className="border-line overflow-hidden rounded-lg border" style={{ width: 180, height: 110, background: "var(--color-bg)" }}
        maskColor="color-mix(in oklab, var(--color-muted) 70%, transparent)"
        nodeColor={(node) => {
          const card = all.find((other) => other.key === node.id);
          const task = card?.node && names.task(card.node);
          if (task && stalled(task)) return "var(--color-waiting)";
          return (task && STATUS_COLOR[task.status]) || "var(--color-muted-fg)";
        }}
      />
    </ReactFlow>
    </div>
  );
}

/** Ao vivo como um canvas sem fim: o usuário no topo, as equipes e os terminais embaixo dele, e o que terminou agora no pé. */
export default function LiveCanvas(props: LiveCanvasProps) {
  return <ReactFlowProvider><Canvas {...props} /></ReactFlowProvider>;
}
