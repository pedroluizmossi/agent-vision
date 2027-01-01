import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import {
  Background, BackgroundVariant, ConnectionMode, MiniMap, Panel, ReactFlow, ReactFlowProvider, useReactFlow,
  type FitViewOptions, type Node, type NodeProps, type OnNodesChange,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { LayoutGridIcon, MessageSquareIcon, MessageSquareOffIcon, MinusIcon, PlusIcon, ScanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { isSettled, type ActiveSession, type NodeRef, type Task } from "@/api";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { conversationRoute } from "@/lib/chats";
import { nodeKey, participantColor, useCommsTrees, USER_KEY, type CommsFlowCard } from "@/lib/comms";
import { useCostDisplay } from "@/lib/cost";
import { canvasPositions, DONE_KEY, liveFlow, type LiveHelper, type LiveTeam } from "@/lib/live-board";
import { chatSize, sameSize } from "@/lib/live-chats";
import { cardHeight, columnPositions, fieldRows, sidePositions, stateColumns, teamColumns, type Arrange, type CardState } from "@/lib/live-view";
import { taskName } from "@/lib/task-name";
import { sessionNow } from "./session-now";
import { CARD, chartPositions, COLUMN, edgeTypes, flowElements, lookHeight, nodeTypes as cardTypes, ROW_GAP } from "../CommsFlow";
import { laneColor, type LaneNames } from "../CommsLanes";
import { STATUS_COLOR } from "../StatusBadge";
import { needsUser } from "../WaitReason";
import { useLiveChats } from "./use-live-chats";
import { useLiveView } from "./use-live-view";
import { ViewControls } from "./ViewControls";

const NOBODY: NodeRef = { kind: "task", id: "" };
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;
// O primeiro enquadramento não encolhe até sumir: o que não couber fica fora da vista, e o minimapa mostra.
const FIRST_FIT = { padding: { x: "40px", top: "88px", bottom: "72px" }, minZoom: 0.65, maxZoom: 1 } as const;
const FIT = { ...FIRST_FIT, minZoom: 0.1 } as const;
// O painel do que espera por você fica por cima, à esquerda. Os enquadramentos desviam dele se ainda sobrar largura para um chat.
const BESIDE_PANEL = { x: undefined, left: "430px", right: "40px" } as const;
const ROOM_BESIDE_PANEL = 430 + 40 + 360;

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
  /** Os de `finished` que esperam uma resposta: têm cartão em qualquer vista. */
  asking: ReadonlySet<string>;
  /** Todas as tarefas: a que tinha o chat aberto e saiu das listas de cima continua no Canvas até o chat fechar. */
  tasks: readonly Task[];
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

function Canvas({ teams, sessions, finished, asking, tasks, opened, onOpen, focus, covered, helpers, helperLink, onHelper, stalled }: LiveCanvasProps) {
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
  // Onde estava o cartão que abre, fecha ou muda de tamanho: ele fica parado na tela, e os outros se arrumam em volta.
  const places = useRef<ReadonlyMap<string, { x: number; y: number }>>(new Map());
  const anchor = useRef<{ key: string; x: number; y: number; reveal: boolean } | null>(null);
  // As conversas que já tiveram cartão desde que a tela abriu.
  const [seen] = useState(() => new Set<string>());
  const chats = useLiveChats(seen, opened?.id, (id) => {
    const key = `task:${id}`;
    const spot = places.current.get(key);
    if (spot) anchor.current = { key, ...spot, reveal: !chats.isOpen(id) };
  });
  const { saved } = chats;
  const { cards, talks, reviews, zone } = useMemo(() => {
    const blank: Omit<CommsFlowCard, "key"> = { node: null, name: null, parent: null, depth: 1, count: 0, rounds: 0, ask: null, answer: null };
    const terminals = sessions.map((session): CommsFlowCard => ({
      ...blank, key: sessionKey(session), node: { kind: "session", agent: session.agent, id: session.id }, name: session.title || t("session.untitled"), parent: USER_KEY,
      live: {
        text: sessionNow(session, t), at: session.last_event_at, active: session.phase === "running" || session.phase === "background",
        source: session.desktop ? "Claude Desktop" : t("live.badgeSession"),
      },
    }));
    const ended = (task: Task): CommsFlowCard => ({ ...blank, key: `task:${task.id}`, node: { kind: "task", id: task.id }, name: taskName(task), depth: 0 });
    // Quem lê a conversa no cartão não a perde porque o turno acabou.
    const reading = (task: Task) => saved[task.id]?.open === true && seen.has(task.id);
    const recent = finished.filter((task) => view.finished || asking.has(task.id) || reading(task)).map(ended);
    const main = liveFlow(teams, new Map(Object.entries(trees)), {
      open: unfolded,
      label: (done, failed) => [done > 0 && t("live.board.done", { count: done }), failed > 0 && t("live.board.failed", { count: failed })].filter(Boolean).join(" · "),
    }, [...terminals, ...recent]);
    const placed = new Set([...main.cards, ...recent].map((card) => card.key));
    const zone = [...recent, ...tasks.filter((task) => isSettled(task.status) && reading(task)).map(ended).filter((card) => !placed.has(card.key))];
    const known = new Set([...main.cards, ...terminals].map((card) => card.key));
    const subs = helpers.filter((helper) => known.has(helper.parent)).map((helper): CommsFlowCard => ({
      ...blank, key: helper.key, node: { kind: "session", agent: helper.agent, id: helper.id }, name: helper.title ?? t("session.untitled"), parent: helper.parent, depth: 3,
      live: { text: helper.text ?? t("live.noLines"), at: helper.at, active: helper.active, source: t("comms.kind.subagent") },
    }));
    return { ...main, cards: [...main.cards, ...terminals, ...subs], zone };
  }, [teams, trees, unfolded, sessions, helpers, finished, asking, tasks, saved, seen, view.finished, t]);

  const names = useMemo<LaneNames>(() => {
    const known = new Map([...tasks, ...teams.flatMap(({ root, members }) => [root, ...members.map(({ task }) => task)]), ...finished].map((task) => [task.id, task]));
    const byHelper = new Map(helpers.map((helper) => [helper.id, helper]));
    const task = (node: NodeRef) => (node.kind === "task" ? known.get(node.id) ?? null : null);
    return {
      current: NOBODY,
      title: () => null,
      task,
      agent: (node) => (node.kind === "session" ? node.agent : task(node)?.agent ?? null),
      link: (node) => node.kind === "session"
        ? (byHelper.has(node.id) ? helperLink(byHelper.get(node.id)!) : <Link to="/sessions/$agent/$sessionId" params={{ agent: node.agent, sessionId: node.id }} />)
        : <Link to={conversationRoute(task(node) ?? { parent_id: null })} params={{ taskId: node.id }} />,
    };
  }, [teams, finished, tasks, helpers, helperLink]);

  const rows = useMemo(() => fieldRows(view), [view]);
  const all = useMemo(() => [...cards, ...zone], [cards, zone]);
  // A altura de cada cartão fechado: depende dos campos da vista.
  const closed = useMemo(() => new Map(all.map((card) => [card.key, lookHeight(card, card.node && names.task(card.node), rows)])), [all, names, rows]);
  // Só tarefas têm mini chat: sessão, subagente, o usuário e o resumo dos terminados não são conversas do agent-vision.
  const talking = all.flatMap((card) => (card.node?.kind === "task" && names.task(card.node)) || []);
  useEffect(() => { for (const { id } of talking) seen.add(id); });
  const grow = useMemo(() => {
    const sizes = new Map(all.flatMap(({ key, node }) => {
      if (node?.kind !== "task" || !saved[node.id]?.open) return [];
      const { w, h } = chatSize(saved[node.id]);
      return [[key, { w: w - CARD, h: h - closed.get(key)! }] as const];
    }));
    return (key: string) => sizes.get(key) ?? sameSize(key);
  }, [all, saved, closed]);
  const sizeOf = (key: string) => ({ width: CARD + grow(key).w, height: closed.get(key)! + grow(key).h });
  const base = useMemo((): { at: ReadonlyMap<string, { x: number; y: number }>; labels: { id: string; text: string; x: number; y: number }[] } => {
    const taskOf = (card: CommsFlowCard) => card.node && names.task(card.node);
    const height = (card: CommsFlowCard) => closed.get(card.key)! + grow(card.key).h;
    if (arrange === "team" || arrange === "state") {
      const columns = arrange === "team" ? teamColumns(cards, zone) : stateColumns(all, (card) => cardState(card, taskOf(card)));
      const { at, labels } = columnPositions(columns, height, CARD, undefined, grow);
      const text = (id: string) => arrange === "state" ? t(`live.look.state.${id}`)
        : id === "solo" ? t("live.look.solo") : id === "finished" ? t("live.board.finished") : cards.find((card) => card.key === id)?.name ?? "";
      return { at, labels: labels.map((label) => ({ ...label, text: text(label.id) })) };
    }
    const tall = cardHeight(rows);
    const { at, label } = canvasPositions(arrange === "right" ? sidePositions(cards, height, SIDE_COLUMN, undefined, grow) : chartPositions(cards, grow, tall), zone, COLUMN, tall + ROW_GAP, grow);
    return { at, labels: zone.length > 0 ? [{ id: "finished", text: t("live.board.finished"), ...label }] : [] };
  }, [arrange, all, cards, zone, rows, names, closed, grow, t]);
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
  const { nodes: placed, edges } = flowElements({
    cards: all, talks: crossing ? talks : [], reviews: crossing ? reviews : [], names,
    look: {
      rows, messages: view.messages, highlight: view.highlight, links, curved: view.lines === "curve", draggable: arrange !== "state",
      color: view.color === "state" ? undefined
        : view.color === "none" ? () => "var(--color-line)"
          : view.color === "team" ? (card) => participantColor(rootOf(card).key)
            : (card) => laneColor(card)["--chat" as keyof CSSProperties] as string,
    }, narrow: false, width: 0, at, movable: true, byState: true,
    avoid: base.labels.map(({ x, y }) => ({ x, y, width: 160, height: 20 })), stalled, chatOf: (task) => chats.of(task.id), grow, mode, t,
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
  const contents = useMemo(() => new Map(placed.map(({ id, data }) => [id, data])), [all, view, talks, reviews, names, stalled, saved, grow, mode, t, selected, unfolded, helpers, opened, onOpen, onHelper]);
  // Cada cartão fica na ordem em que apareceu: ao mudar de ordem, o React tiraria o elemento do lugar, e o navegador zeraria a rolagem
  // do chat dentro dele. Onde ele aparece na tela quem diz é `position`.
  const [ranks] = useState(() => new Map<string, number>());
  for (const { id } of placed) if (!ranks.has(id)) ranks.set(id, ranks.size);
  const nodes = placed.map((node) => ({ ...node, data: contents.get(node.id)! })).sort((a, b) => ranks.get(a.id)! - ranks.get(b.id)!);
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
    if (spot) void flow.setCenter(spot.x + sizeOf(`task:${focus.id}`).width / 2, spot.y + sizeOf(`task:${focus.id}`).height / 2, { zoom: 1, duration: 300 });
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
      const over = x + (spot.x + sizeOf(selected).width) * zoom + 24 - (area.current?.clientWidth ?? Infinity);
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
    return inView(x + from.x * zoom, sizeOf(key).width, area.current.clientWidth) && inView(y + from.y * zoom, sizeOf(key).height, area.current.clientHeight) ? from : null;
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
    const right = past(view.x + spot.x * zoom, sizeOf(from.key).width, area.current.clientWidth);
    const down = past(view.y + spot.y * zoom, sizeOf(from.key).height, area.current.clientHeight);
    if (right > 0 || down > 0) void flow.setViewport({ x: view.x - right, y: view.y - down, zoom }, { duration: 300 });
    // `held` e `sizeOf` leem o mesmo `at`, `base` e `grow` deste desenho.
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

  // Outro arranjo é outro desenho: a vista de antes mostraria um canto dele.
  const firstFit: FitViewOptions = covered ? { ...FIRST_FIT, padding: { ...FIRST_FIT.padding, ...BESIDE_PANEL } } : FIRST_FIT;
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
    <div ref={measure} className="h-full w-full" onFocusCapture={({ target, currentTarget }) => {
      // Um menu aberto de dentro do chat também passa por aqui, mas está fora do Canvas.
      if (currentTarget.contains(target)) using.current = target.closest("section") ? target.closest<HTMLElement>(".react-flow__node")?.dataset.id ?? null : null;
    }}>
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