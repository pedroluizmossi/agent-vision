import { useEffect, useRef, useState } from "react";
import {
  Background, BaseEdge, getSmoothStepPath, Handle, MarkerType, Position, ReactFlow, getBezierPath, useReactFlow,
  type Edge, type EdgeProps, type Node, type NodeProps,
} from "@xyflow/react";
import {
  AppWindow, Boxes, Cable, Database, FolderGit2, Globe, Keyboard, Layers, MessagesSquare, Monitor,
  PanelsTopLeft, Play, Plug, Radio, RefreshCw, Server, SlidersHorizontal, Terminal, Waves, Webhook,
  Workflow, Maximize, Minus, Plus, Scan, Minimize, ChevronRight, type LucideIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { graph, vertices, type Vertex } from "./model";
import "@xyflow/react/dist/base.css";
import "./architecture.css";

export const symbols: Record<string, LucideIcon> = {
  Monitor, Server, Workflow, Cable, Radio, Waves, Play, Terminal, Webhook, Database, FolderGit2,
  PanelsTopLeft, MessagesSquare, SlidersHorizontal, Keyboard, Layers, AppWindow, RefreshCw,
  Plug, Boxes, Globe, GitBranch: Workflow,
};
const size = { width: 158, height: 72 };
type Station = Node<{ item: Vertex; active: boolean; dim: boolean; metric?: string; pick: () => void }, "station">;
type Wire = Edge<{ hot: boolean; dim: boolean; label: string; running: boolean }, "wire">;
function Card({ data }: NodeProps<Station>) {
  const { t } = useTranslation();
  const { item, active, dim, metric } = data;
  const Icon = symbols[item.icon];
  return (
    <div className="arch-card" data-layer={item.layer} data-active={active} data-dim={dim}>
      {Object.values(Position).flatMap((pos) => (["target", "source"] as const).map((kind) =>
        <Handle key={kind + pos} id={kind + pos} position={pos} type={kind} isConnectable={false} />))}
      <button className="nodrag" onClick={data.pick} aria-pressed={active}>
        <span className="arch-icon"><Icon size={20} aria-hidden /></span>
        <span className="min-w-0">
          <span className="block text-xs font-medium">{metric ?? t(`arch.${item.layer}`)}</span>
          <strong className="block text-sm">{item.label}</strong>
        </span>
        {item.view && <ChevronRight aria-hidden className="absolute end-1 top-2 size-3.5 opacity-60" />}
      </button>
    </div>
  );
}

function WirePath(props: EdgeProps<Wire>) {
  const { id, data, sourceX: x, targetX: tx, sourceY: y, targetY: ty } = props;
  // As ligações entre colunas distantes passam no espaço entre as linhas.
  let [path, cx, cy] = Math.abs(tx - x) > 300
    ? getSmoothStepPath({ ...props, borderRadius: 12 }) : getBezierPath(props);
  // O acesso do Manager ao banco contorna o Runner pela faixa livre entre colunas.
  if (id === "save" && ty - y > 200) {
    const lane = x + 40;
    path = `M ${x} ${y} q 40 0 40 34 V ${ty - 34} Q ${lane} ${ty} ${tx} ${ty}`;
    cx = lane;
    cy = ty - 58;
  }
  if (id === "agents-runner" || id === "runner-agents") {
    const lift = id === "agents-runner" ? 26 : -26;
    path = `M ${x} ${y} C ${cx} ${y+lift} ${cx} ${ty+lift} ${tx} ${ty}`;
    cy += lift * 0.75;
  }
  if (id === "api-daemon") cx += 95;
  return (
    <g className="arch-wire" data-hot={data?.hot} data-dim={data?.dim}>
      <BaseEdge id={id} path={path} markerEnd={props.markerEnd} interactionWidth={21} />
      <text x={cx} y={cy - 7} textAnchor="middle">{data?.label}</text>
      {data?.running && <circle r="4" fill="var(--color-running)" className="arch-pulse">
        <animateMotion dur="1.35s" repeatCount="indefinite" path={path} />
      </circle>}
    </g>
  );
}
const nodeTypes = { station: Card };
const edgeTypes = { wire: WirePath };
const fit = { padding: { x: "22px", top: "18px", bottom: "53px" }, maxZoom: 1.5 } as const;
function Tools({ expanded, toggle }: { expanded: boolean; toggle: () => void }) {
  const { t } = useTranslation();
  const { zoomIn, zoomOut, fitView } = useReactFlow();
  return (
    <div className="arch-tools">
      <button aria-label={t("arch.less")} title={t("arch.less")} onClick={() => void zoomOut()}><Minus aria-hidden size={16} /></button>
      <button aria-label={t("arch.more")} title={t("arch.more")} onClick={() => void zoomIn()}><Plus aria-hidden size={16} /></button>
      <button aria-label={t("arch.fit")} title={t("arch.fit")} onClick={() => void fitView(fit)}><Scan aria-hidden size={16} /></button>
      <button aria-label={t(expanded ? "arch.exit" : "arch.expand")} title={t(expanded ? "arch.exit" : "arch.expand")} onClick={toggle}>
        {expanded ? <Minimize aria-hidden size={16} /> : <Maximize aria-hidden size={16} />}
      </button>
    </div>
  );
}

export function FlowCanvas({ view, selection, pick, sim, playing, expanded, toggle, metrics }: {
  view: string; selection: string; sim: boolean; pick: (id: string) => void; playing: boolean;
  expanded: boolean; toggle: () => void; metrics: Record<string, string>;
}) {
  const { t } = useTranslation();
  const [hover, setHover] = useState("");
  const { positions, edges } = graph(view);
  const focus = sim ? selection : hover || selection;
  const connection = edges.find((e) => e.id === focus);
  const related = new Set([focus]);
  for (const e of edges) {
    if ([e.from, e.to, e.id].includes(focus)) {
      related.add(e.from);
      related.add(e.to);
    }
  }
  const nodes: Station[] = Array.from(positions, ([id, position]) => ({
    id, position, ...size, type: "station", focusable: false,
    data: { item: vertices[id], active: id === focus || !!connection && related.has(id),
      dim: !!focus && !related.has(id), pick: () => pick(id), metric: metrics[id] },
  }));
  const wires: Wire[] = edges.map(({ id, from, to, label }) => {
    const a = positions.get(from)!;
    const b = positions.get(to)!;
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const hot = [id, from, to].includes(focus);
    const horizontal = Math.abs(dx) > Math.abs(dy) && Math.abs(dx) < 400;
    const save = id === "save" && dy > 200;
    const src = save ? "right" : horizontal ? dx > 0 ? "right" : "left" : dy > 0 ? "bottom" : "top";
    const dst = save ? "right" : horizontal ? dx > 0 ? "left" : "right" : dy > 0 ? "top" : "bottom";
    return {
      id, source: from, target: to, sourceHandle: "source" + src, targetHandle: "target" + dst,
      type: "wire", ariaLabel: `${vertices[from].label} → ${vertices[to].label} · ${label}`,
      markerEnd: { type: MarkerType.ArrowClosed, color: hot ? "var(--color-running)" : "var(--color-muted-fg)" },
      data: { hot, dim: !!focus && !hot, label, running: playing && id === selection },
    };
  });
  const host = useRef<HTMLDivElement>(null);
  const [instance, setInstance] = useState<ReturnType<typeof useReactFlow<Station, Wire>>>();
  const lastSize = useRef("");
  useEffect(() => {
    if (!instance || !host.current) return;
    const observer = new ResizeObserver(([entry]) => {
      const size = entry.contentRect.width + "x" + entry.contentRect.height;
      const resized = size !== lastSize.current;
      lastSize.current = size;
      if (entry.contentRect.width < 700 && selection) {
        const link = graph(view).edges.find((edge) => edge.id === selection);
        const ids = link ? [link.from, link.to] : [selection];
        void instance.fitView({ ...fit, maxZoom: 1, nodes: ids.map((id) => ({ id })) });
      } else if (resized || !selection) {
        void instance.fitView(fit);
      }
    });
    observer.observe(host.current);
    return () => observer.disconnect();
  }, [instance, view, selection]);
  return (
    <div className="arch-canvas" ref={host} aria-label={t("arch.map")}>
      <ReactFlow<Station, Wire> nodes={nodes} edges={wires} nodeTypes={nodeTypes} edgeTypes={edgeTypes}
        onInit={setInstance} fitView fitViewOptions={fit} minZoom={0.27} maxZoom={2.5}
        nodesDraggable={false} nodesConnectable={false} deleteKeyCode={null} zoomOnScroll={false}
        preventScrolling={false} panOnDrag onPaneClick={() => !sim && pick("")}
        onNodeMouseEnter={(_, node) => setHover(node.id)} onNodeMouseLeave={() => setHover("")}
        onEdgeClick={(_, edge) => pick(edge.id)} onEdgeMouseEnter={(_, edge) => setHover(edge.id)}
        onEdgeMouseLeave={() => setHover("")}>
        <Background gap={18} size={1.15} color="var(--ui-border)" />
        <Tools expanded={expanded} toggle={toggle} />
      </ReactFlow>
    </div>
  );
}
