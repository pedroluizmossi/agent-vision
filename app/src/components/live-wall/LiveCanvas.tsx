import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import {
  Background, BackgroundVariant, ConnectionMode, MiniMap, Panel, ReactFlow, ReactFlowProvider, useReactFlow,
  type Node, type NodeProps, type OnNodesChange,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { LayoutGridIcon, MessageSquareIcon, MessageSquareOffIcon, MinusIcon, PlusIcon, ScanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { isSettled, type ActiveSession, type NodeRef, type Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { conversationRoute } from "@/lib/chats";
import { nodeKey, useCommsTrees, USER_KEY, type CommsFlowCard } from "@/lib/comms";
import { useCostDisplay } from "@/lib/cost";
import { canvasPositions, DONE_KEY, liveFlow, type LiveHelper, type LiveTeam } from "@/lib/live-board";
import { chatSize, sameSize } from "@/lib/live-chats";
import { taskName } from "@/lib/task-name";
import { sessionNow } from "./session-now";
import { useLiveChats } from "./use-live-chats";
import { CARD, chartPositions, COLUMN, edgeTypes, flowElements, HEIGHT, nodeTypes as cardTypes, ROW } from "../CommsFlow";
import type { LaneNames } from "../CommsLanes";
import { STATUS_COLOR } from "../StatusBadge";

const NOBODY: NodeRef = { kind: "task", id: "" };
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;
// O primeiro enquadramento não encolhe até sumir: o que não couber fica fora da vista, e o minimapa mostra.
const FIRST_FIT = { padding: { x: "40px", top: "56px", bottom: "72px" }, minZoom: 0.65, maxZoom: 1 } as const;
const FIT = { ...FIRST_FIT, minZoom: 0.1 } as const;
// O painel do que espera por você fica por cima, à esquerda. Os enquadramentos desviam dele se ainda sobrar largura para um chat.
const BESIDE_PANEL = { x: undefined, left: "430px", right: "40px" } as const;
const ROOM_BESIDE_PANEL = 430 + 40 + 360;

type LabelNode = Node<{ text: string }, "label">;
const Label = ({ data }: NodeProps<LabelNode>) => <h2 className="text-muted-fg text-sm font-semibold whitespace-nowrap">{data.text}</h2>;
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
  // Quanto cada cartão foi arrastado do lugar dele. Os de baixo somam o de quem está em cima, e a equipe anda junta.
  const [moved, setMoved] = usePersistentState<Record<string, { x: number; y: number }>>("av.live.moved", {}, 300);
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
    const zone = finished.map((task): CommsFlowCard => ({ ...blank, key: `task:${task.id}`, node: { kind: "task", id: task.id }, name: taskName(task), depth: 0 }));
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
  }, [teams, trees, unfolded, sessions, helpers, finished, t]);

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

  const all = useMemo(() => [...cards, ...zone], [cards, zone]);
  // Só tarefas têm mini chat: sessão, subagente, o usuário e o resumo dos terminados não são conversas do agent-vision.
  const talking = all.flatMap((card) => (card.node?.kind === "task" && names.task(card.node)) || []);
  // Onde estava o cartão que abre, fecha ou muda de tamanho: ele fica parado na tela, e os outros se arrumam em volta.
  const places = useRef<ReadonlyMap<string, { x: number; y: number }>>(new Map());
  const anchor = useRef<{ key: string; x: number; y: number; reveal: boolean } | null>(null);
  const chats = useLiveChats(new Set(talking.map((task) => task.id)), opened?.id, (id) => {
    const key = `task:${id}`;
    const spot = places.current.get(key);
    if (spot) anchor.current = { key, ...spot, reveal: !chats.isOpen(id) };
  });
  const { saved } = chats;
  const grow = useMemo(() => {
    const sizes = new Map(all.flatMap(({ key, node }) => {
      if (node?.kind !== "task" || !saved[node.id]?.open) return [];
      const { w, h } = chatSize(saved[node.id]);
      return [[key, { w: w - CARD, h: h - HEIGHT }] as const];
    }));
    return (key: string) => sizes.get(key) ?? sameSize(key);
  }, [all, saved]);
  const base = useMemo(() => canvasPositions(chartPositions(cards, grow), zone, COLUMN, ROW, grow), [cards, zone, grow]);
  const at = useMemo(() => {
    const parents = new Map(all.map((card) => [card.key, card.parent]));
    return new Map(all.map((card) => {
      const spot = { ...base.at.get(card.key)! };
      for (let key: string | null = card.key; key; key = parents.get(key) ?? null) {
        spot.x += moved[key]?.x ?? 0;
        spot.y += moved[key]?.y ?? 0;
      }
      return [card.key, spot];
    }));
  }, [all, base, moved]);

  const selected = opened && all.find((card) => card.node?.id === opened.id)?.key;
  const { nodes: placed, edges } = flowElements({
    cards: all, talks, reviews, names, narrow: false, width: 0, at, movable: true, byState: true, avoid: zone.length > 0 ? [{ ...base.label, width: 160, height: 20 }] : [], stalled, chatOf: (task) => chats.of(task.id), grow, mode, t,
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
  // Arrastar só muda os lugares: com o mesmo conteúdo, nenhum cartão se redesenha a cada passo do mouse.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- tudo o que `flowElements` recebe, menos `at`
  const contents = useMemo(() => new Map(placed.map(({ id, data }) => [id, data])), [all, talks, reviews, names, stalled, saved, grow, mode, t, selected, unfolded, helpers, opened, onOpen, onHelper]);
  const nodes = placed.map((node) => ({ ...node, data: contents.get(node.id)! }));
  const label: LabelNode[] = zone.length > 0
    ? [{ id: "label:finished", type: "label", position: base.label, data: { text: t("live.board.finished") }, draggable: false, selectable: false, initialWidth: 160, initialHeight: 20 }] : [];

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
    if (spot) void flow.setCenter(spot.x + (CARD + grow(`task:${focus.id}`).w) / 2, spot.y + (HEIGHT + grow(`task:${focus.id}`).h) / 2, { zoom: 1, duration: 300 });
    // Só quando alguém pede: a posição muda enquanto se arrasta.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);

  // A conversa ao lado estreita o canvas: se ela cobriu o cartão clicado, a vista anda só o que falta para ele aparecer.
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const spot = selected && at.get(selected);
    if (!spot) return;
    const timer = setTimeout(() => {
      const { x, y, zoom } = flow.getViewport();
      const over = x + (spot.x + CARD + grow(selected).w) * zoom + 24 - (area.current?.clientWidth ?? Infinity);
      if (over > 0) void flow.setViewport({ x: x - over, y, zoom }, { duration: 300 });
    }, 50);
    return () => clearTimeout(timer);
    // Só ao abrir: arrastar o cartão ou o canvas depois é escolha de quem usa.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  // O cartão da conversa em uso. Mandar uma mensagem tira a que terminou de "Terminou agora", e o fim do turno a devolve: ele também
  // fica parado, senão o campo sairia da vista de quem está escrevendo.
  const using = useRef<string | null>(null);
  const before = useRef(base.at);
  const held = () => {
    const key = using.current;
    const [was, now, spot] = key ? [before.current.get(key), base.at.get(key), at.get(key)] : [];
    if (!key || !was || !now || !spot || !area.current || (was.x === now.x && was.y === now.y)) return null;
    const from = { key, x: spot.x + was.x - now.x, y: spot.y + was.y - now.y, reveal: false };
    const { x, y, zoom } = flow.getViewport();
    const inView = (start: number, size: number, room: number) => start < room && start + size * zoom > 0;
    // Só o deslocamento do layout conta, e só com ele à vista: quem já foi olhar outra parte do desenho não é puxado.
    return inView(x + from.x * zoom, CARD + grow(key).w, area.current.clientWidth) && inView(y + from.y * zoom, HEIGHT + grow(key).h, area.current.clientHeight) ? from : null;
  };
  useLayoutEffect(() => {
    places.current = at;
    const from = anchor.current ?? held();
    const spot = from && at.get(from.key);
    anchor.current = null;
    before.current = base.at;
    if (!spot) return;
    const { x, y, zoom } = flow.getViewport();
    const view = { x: x + (from.x - spot.x) * zoom, y: y + (from.y - spot.y) * zoom, zoom };
    if (view.x !== x || view.y !== y) void flow.setViewport(view);
    if (!from.reveal || !area.current) return;
    // O chat que acabou de abrir e passou da borda: a vista anda só o que falta, sem esconder o cabeçalho dele.
    const past = (start: number, size: number, room: number) => Math.max(0, Math.min(start + size * zoom + 24 - room, start - 24));
    const right = past(view.x + spot.x * zoom, CARD + grow(from.key).w, area.current.clientWidth);
    const down = past(view.y + spot.y * zoom, HEIGHT + grow(from.key).h, area.current.clientHeight);
    if (right > 0 || down > 0) void flow.setViewport({ x: view.x - right, y: view.y - down, zoom }, { duration: 300 });
    // `held` lê o mesmo `at`, `base` e `grow` deste desenho.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at, flow, grow]);

  const frameAll = () => {
    const beside = covered && (area.current?.clientWidth ?? 0) >= ROOM_BESIDE_PANEL;
    return flow.fitView({ ...FIT, ...(beside && { padding: { ...FIT.padding, ...BESIDE_PANEL } }), duration: 300 });
  };
  const active = talking.filter((task) => !isSettled(task.status));
  // Cada "Abrir todos" enquadra, mesmo com todos já abertos.
  const [framed, setFramed] = useState(0);
  const openAll = () => {
    chats.setOpen(active.map((task) => task.id), true);
    setFramed(framed + 1);
  };
  useEffect(() => {
    if (framed === 0) return;
    const frame = requestAnimationFrame(() => void frameAll());
    return () => cancelAnimationFrame(frame);
    // Só a pedido: o painel que aparece ou some depois não mexe na vista.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [framed]);

  return (
    <div ref={area} className="h-full w-full" onFocusCapture={({ target, currentTarget }) => {
      // Um menu aberto de dentro do chat também passa por aqui, mas está fora do Canvas.
      if (currentTarget.contains(target)) using.current = target.closest("section") ? target.closest<HTMLElement>(".react-flow__node")?.dataset.id ?? null : null;
    }}>
    <ReactFlow
      style={THEME} nodes={[...nodes, ...label]} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes} connectionMode={ConnectionMode.Loose} onNodesChange={move}
      fitView fitViewOptions={covered ? { ...FIRST_FIT, padding: { ...FIRST_FIT.padding, ...BESIDE_PANEL } } : FIRST_FIT} minZoom={0.1} maxZoom={2} nodeDragThreshold={4}
      nodesConnectable={false} nodesFocusable={false} edgesFocusable={false} deleteKeyCode={null}
      onEdgeClick={(_, edge) => {
        const node = all.find((card) => card.key === (edge.data?.open ?? edge.data?.from))?.node;
        if (node) onOpen({ kind: node.kind, id: node.id });
      }}
      aria-label={t("live.title")} proOptions={{ hideAttribution: true }}
    >
      <Background variant={BackgroundVariant.Dots} gap={22} size={1.5} color="color-mix(in oklab, var(--color-fg) 22%, transparent)" />
      {/* À direita fica o minimapa: numa tela estreita, os botões quebram a linha antes dele. */}
      <Panel position="bottom-left" className="flex max-w-[calc(100%-14rem)] flex-wrap-reverse gap-1">
        {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, frameAll]] as const).map(([key, Icon, act]) => (
          <Button key={key} aria-label={t(`workflows.editor.${key}`)} title={t(`workflows.editor.${key}`)} onClick={() => void act()}><Icon aria-hidden className="size-4" /></Button>
        ))}
        {Object.keys(moved).length > 0 && (
          <Button onClick={() => setMoved({})} className="text-xs"><LayoutGridIcon aria-hidden className="size-4" /> {t("live.board.tidy")}</Button>
        )}
        {talking.length > 0 && (
          <>
            <Button onClick={openAll} disabled={active.length === 0} title={t("live.chat.openAllHint")} className="text-xs"><MessageSquareIcon aria-hidden className="size-4" /> {t("live.chat.openAll")}</Button>
            <Button onClick={() => chats.setOpen(talking.filter((task) => chats.isOpen(task.id)).map((task) => task.id), false)} disabled={!talking.some((task) => chats.isOpen(task.id))} className="text-xs">
              <MessageSquareOffIcon aria-hidden className="size-4" /> {t("live.chat.closeAll")}
            </Button>
          </>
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
