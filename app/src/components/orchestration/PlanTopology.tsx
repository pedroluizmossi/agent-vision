import { useEffect, useMemo, useRef, useState } from "react";
import {
  Background,
  BackgroundVariant,
  Handle,
  MarkerType,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import {
  BotIcon,
  CheckCircle2Icon,
  ClockIcon,
  EyeIcon,
  MinusIcon,
  NetworkIcon,
  OctagonAlertIcon,
  PlayIcon,
  PlusIcon,
  ScanIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { AGENT_LABEL, type PlanStageRun, type PlanState } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { count, elapsed, money } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";
import { AgentFace } from "../TaskFace";
import { itemStageLabel, itemVisualState } from "./SegmentedProgress";
import { PlainButton } from "@/components/PlainButton";
import "./orchestration.css";

export const LEAD_NODE_ID = "__lead__";
export const FINISH_NODE_PREFIX = "finish:";

type LeadNodeData = {
  plan: PlanState;
  selected: boolean;
  vertical: boolean;
  onSelect: () => void;
};

type ItemNodeData = {
  plan: PlanState;
  item: PlanState["items"][number];
  selected: boolean;
  vertical: boolean;
  onSelect: () => void;
};

type FinishNodeData = {
  run: PlanStageRun;
  selected: boolean;
  vertical: boolean;
  onSelect: () => void;
};

type LeadNodeType = Node<LeadNodeData, "lead">;
type ItemNodeType = Node<ItemNodeData, "item">;
type FinishNodeType = Node<FinishNodeData, "finish">;
type TopoNode = LeadNodeType | ItemNodeType | FinishNodeType;

function LiveTool({ tool }: { tool: NonNullable<PlanState["tasks"][number]["tool"]> }) {
  const { t } = useTranslation();
  const now = useNow(1000);
  return (
    <span className="text-running block truncate font-mono text-[11px]">
      {t("orch.tool", { name: tool.name, time: elapsed(now - Date.parse(tool.at)) })}
    </span>
  );
}

const STATE_ACCENT = {
  accepted: "bg-completed",
  review: "bg-waiting",
  running: "bg-running",
  blocked: "bg-failed",
  open: "bg-muted-fg/35",
} as const;

const STATE_TEXT = {
  accepted: "text-completed",
  review: "text-waiting",
  running: "text-running",
  blocked: "text-failed",
  open: "text-muted-fg",
} as const;

const STATE_ICON = {
  accepted: CheckCircle2Icon,
  review: EyeIcon,
  running: PlayIcon,
  blocked: OctagonAlertIcon,
  open: ClockIcon,
} as const;

function LeadNode({ data }: NodeProps<LeadNodeType>) {
  const { t } = useTranslation();
  const { plan, selected, onSelect } = data;
  const leader = plan.tasks[0];
  const running = leader?.status === "running";
  const paused = plan.policy.paused;
  const state = running ? "running" : paused ? "review" : plan.next === "done" ? "accepted" : plan.next === "blocked" ? "blocked" : "open";

  return (
    <div
      className="orch-node orch-node-lead"
      data-selected={selected}
      data-state={state}
      data-brand={leader ? AGENT_BRAND[leader.agent] : undefined}
    >
      <Handle type="source" position={data.vertical ? Position.Bottom : Position.Right} id="out" isConnectable={false} />
      <span aria-hidden className={cx("orch-accent", leader ? "bg-brand" : "bg-primary")} data-brand={leader ? AGENT_BRAND[leader.agent] : undefined} />
      <PlainButton
        onClick={onSelect}
        aria-pressed={selected}
        className="nodrag flex w-full cursor-pointer flex-col gap-2 p-3 ps-4 text-start"
      >
        <div className="flex items-center justify-between gap-2">
          <span className="text-primary inline-flex items-center gap-1.5 text-[11px] font-semibold tracking-wide uppercase">
            <NetworkIcon aria-hidden className="size-3.5" />
            {t("orch.lead")}
          </span>
          {leader && (
            <span className="text-muted-fg inline-flex items-center gap-1 text-[11px]">
              <AgentFace agent={leader.agent} size="xs" />
              <span>{AGENT_LABEL[leader.agent]}</span>
            </span>
          )}
        </div>
        <strong className="text-fg line-clamp-2 text-sm leading-snug font-semibold">{plan.lead.title}</strong>
        {leader?.tool && <LiveTool tool={leader.tool} />}
        <div className="text-muted-fg flex items-center justify-between gap-2 pt-0.5 text-[11px] tabular-nums">
          <span className={cx("font-medium", paused ? "text-waiting" : running ? "text-running" : "text-muted-fg")}>
            {paused ? t("plan.next.paused") : leader ? t(`task.status.${leader.status}`) : t(`plan.next.${plan.next}`)}
          </span>
          <span>{money(plan.spent)}</span>
        </div>
      </PlainButton>
    </div>
  );
}

function ItemNode({ data }: NodeProps<ItemNodeType>) {
  const { t } = useTranslation();
  const { plan, item, selected, onSelect } = data;
  const owner = plan.tasks.find((r) => r.id === item.execution_id);
  const state = itemVisualState(plan, item);
  const Icon = STATE_ICON[state];
  const proven = item.criteria.filter((_, i) => item.evidence[i]).length;

  return (
    <div
      className="orch-node"
      data-selected={selected}
      data-state={state}
      data-brand={owner ? AGENT_BRAND[owner.agent] : undefined}
    >
      <Handle type="target" position={data.vertical ? Position.Top : Position.Left} id="in" isConnectable={false} />
      <Handle type="source" position={data.vertical ? Position.Bottom : Position.Right} id="out" isConnectable={false} />
      <span aria-hidden className={cx("orch-accent", STATE_ACCENT[state])} />
      <PlainButton
        onClick={onSelect}
        aria-pressed={selected}
        className="nodrag flex w-full cursor-pointer flex-col gap-1.5 p-3 ps-4 text-start"
      >
        <div className="flex items-center justify-between gap-2">
          <span className={cx("inline-flex min-w-0 items-center gap-1 truncate text-[11px] font-medium", STATE_TEXT[state])}>
            <Icon aria-hidden className="size-3.5 shrink-0" />
            <span className="truncate">{itemStageLabel(plan, item, t)}</span>
          </span>
          {owner && (
            <span className="shrink-0" title={AGENT_LABEL[owner.agent]}>
              <AgentFace agent={owner.agent} size="xs" />
            </span>
          )}
        </div>
        <strong className="text-fg line-clamp-2 text-xs leading-snug font-semibold">{item.title}</strong>
        {owner?.tool && <LiveTool tool={owner.tool} />}
        <div className="text-muted-fg flex items-center justify-between gap-2 pt-0.5 text-[11px] tabular-nums">
          <span>
            {item.criteria.length > 0
              ? `${count(proven)}/${count(item.criteria.length)}`
              : owner ? t("plan.turns", { n: count(owner.turns) }) : "—"}
          </span>
          {owner?.cost != null && <span>{money(owner.cost)}</span>}
        </div>
      </PlainButton>
    </div>
  );
}

function FinishNode({ data }: NodeProps<FinishNodeType>) {
  const { t } = useTranslation();
  const { run, selected, onSelect } = data;
  const state =
    run.status === "done" ? "accepted"
      : run.status === "running" ? "running"
        : run.status === "waiting_approval" ? "review"
          : run.status === "failed" ? "blocked"
            : "open";
  const Icon = STATE_ICON[state];
  return (
    <div className="orch-node" data-selected={selected} data-state={state}>
      <Handle type="target" position={data.vertical ? Position.Top : Position.Left} id="in" isConnectable={false} />
      <Handle type="source" position={data.vertical ? Position.Bottom : Position.Right} id="out" isConnectable={false} />
      <span aria-hidden className={cx("orch-accent", STATE_ACCENT[state])} />
      <PlainButton
        onClick={onSelect}
        aria-pressed={selected}
        className="nodrag flex w-full cursor-pointer flex-col gap-1.5 p-3 ps-4 text-start"
      >
        <div className="flex items-center justify-between gap-2">
          <span className={cx("inline-flex min-w-0 items-center gap-1 truncate text-[11px] font-medium", STATE_TEXT[state])}>
            <Icon aria-hidden className="size-3.5 shrink-0" />
            <span className="truncate">{t(`orch.stageRun.${run.status}`)}</span>
          </span>
          <BotIcon aria-hidden className="text-primary size-3.5 shrink-0" />
        </div>
        <strong className="text-fg line-clamp-2 text-xs leading-snug font-semibold">{run.label}</strong>
      </PlainButton>
    </div>
  );
}

const nodeTypes = { lead: LeadNode, item: ItemNode, finish: FinishNode };
// Embaixo, o espaço dos botões de zoom.
const FIT_OPTIONS = { padding: { top: "20px", x: "20px", bottom: "60px" }, maxZoom: 1.15 } as const;

/** Calcula camadas topológicas a partir das dependências das entregas: da esquerda para a direita ou, numa coluna alta, de cima para baixo. */
function layoutPlan(plan: PlanState, selectedId: string, onSelect: (id: string) => void, vertical: boolean): { nodes: TopoNode[]; edges: Edge[] } {
  const tasks = plan.items.filter((item) => item.kind === "task");
  const ids = new Set(tasks.map((t) => t.id));
  const depth = new Map<string, number>();

  const computeDepth = (id: string, visiting = new Set<string>()): number => {
    const cached = depth.get(id);
    if (cached != null) return cached;
    if (visiting.has(id)) return 1;
    visiting.add(id);
    const item = tasks.find((t) => t.id === id);
    const deps = (item?.dependencies ?? []).filter((d) => ids.has(d));
    const d = deps.length ? Math.max(...deps.map((dep) => computeDepth(dep, visiting))) + 1 : 1;
    depth.set(id, d);
    return d;
  };

  for (const task of tasks) computeDepth(task.id);

  const columns = new Map<number, PlanState["items"][number][]>();
  for (const task of tasks) {
    const col = depth.get(task.id) ?? 1;
    const list = columns.get(col) ?? [];
    list.push(task);
    columns.set(col, list);
  }

  const colGap = 310;
  const rowGap = 132;
  const maxRows = Math.max(1, ...Array.from(columns.values(), (list) => list.length));
  const totalHeight = (maxRows - 1) * rowGap;

  const nodes: TopoNode[] = [
    {
      id: LEAD_NODE_ID,
      type: "lead",
      position: { x: 0, y: totalHeight / 2 },
      draggable: false,
      data: { vertical, plan, selected: selectedId === LEAD_NODE_ID, onSelect: () => onSelect(LEAD_NODE_ID) },
    },
  ];

  for (const [col, list] of [...columns.entries()].sort((a, b) => a[0] - b[0])) {
    const colHeight = (list.length - 1) * rowGap;
    const startY = (totalHeight - colHeight) / 2;
    list.forEach((item, idx) => {
      nodes.push({
        id: item.id,
        type: "item",
        position: { x: col * colGap + 24, y: startY + idx * rowGap },
        draggable: false,
        data: { vertical, plan, item, selected: selectedId === item.id, onSelect: () => onSelect(item.id) },
      });
    });
  }

  const edges: Edge[] = [];
  for (const item of tasks) {
    const state = itemVisualState(plan, item);
    const deps = item.dependencies.filter((d) => ids.has(d));
    const sources = deps.length ? deps : [LEAD_NODE_ID];
    for (const source of sources) {
      const sourceItem = tasks.find((t) => t.id === source);
      const done = sourceItem ? sourceItem.status === "accepted" : state === "accepted";
      const active = state === "running";
      const stroke = active
        ? "var(--color-running)"
        : done
          ? "color-mix(in oklch, var(--color-completed) 70%, var(--color-line))"
          : state === "review"
            ? "color-mix(in oklch, var(--color-waiting) 70%, var(--color-line))"
            : "color-mix(in oklch, var(--color-fg) 24%, var(--color-line))";
      edges.push({
        id: `${source}->${item.id}`,
        source,
        target: item.id,
        type: "smoothstep",
        className: active ? "orch-edge-active" : undefined,
        style: { stroke, strokeWidth: active ? 2 : 1.5 },
        markerEnd: { type: MarkerType.ArrowClosed, width: 14, height: 14, color: stroke },
      });
    }
  }

  // Etapas pós-plano (on_finish) conectadas em sequência após as últimas entregas.
  const finishRuns = plan.finish_runs ?? [];
  if (finishRuns.length > 0) {
    const maxCol = Math.max(1, ...columns.keys());
    const dependents = new Set(tasks.flatMap((t) => t.dependencies));
    const leaves = tasks.filter((t) => !dependents.has(t.id)).map((t) => t.id);
    const leafSources = leaves.length > 0 ? leaves : [LEAD_NODE_ID];
    let prevSources = leafSources;
    finishRuns.forEach((run, idx) => {
      const nodeId = `${FINISH_NODE_PREFIX}${run.stage_id}`;
      nodes.push({
        id: nodeId,
        type: "finish",
        position: { x: (maxCol + 1 + idx) * colGap + 24, y: totalHeight / 2 },
        draggable: false,
        data: { vertical, run, selected: selectedId === nodeId, onSelect: () => onSelect(nodeId) },
      });
      const active = run.status === "running";
      const stroke = active
        ? "var(--color-running)"
        : run.status === "done"
          ? "color-mix(in oklch, var(--color-completed) 70%, var(--color-line))"
          : run.status === "waiting_approval"
            ? "color-mix(in oklch, var(--color-waiting) 70%, var(--color-line))"
            : "color-mix(in oklch, var(--color-primary) 45%, var(--color-line))";
      for (const source of prevSources) {
        edges.push({
          id: `${source}->${nodeId}`,
          source,
          target: nodeId,
          type: "smoothstep",
          className: active ? "orch-edge-active" : undefined,
          style: { stroke, strokeWidth: active ? 2 : 1.5 },
          markerEnd: { type: MarkerType.ArrowClosed, width: 14, height: 14, color: stroke },
        });
      }
      prevSources = [nodeId];
    });
  }

  if (vertical) {
    // As camadas descem, e as entregas da mesma camada ficam lado a lado.
    for (const node of nodes) {
      const lead = node.type === "lead" ? 10 : 0; // O cartão do coordenador é mais largo.
      node.position = { x: (node.position.y / rowGap) * 290 - lead, y: (node.position.x / colGap) * 160 };
    }
  }
  return { nodes, edges };
}

function CanvasControls() {
  const { t } = useTranslation();
  const { zoomIn, zoomOut, fitView } = useReactFlow();
  return (
    <div className="orch-tools">
      <PlainButton aria-label={t("arch.less")} title={t("arch.less")} onClick={() => void zoomOut()}>
        <MinusIcon aria-hidden className="size-3.5" />
      </PlainButton>
      <PlainButton aria-label={t("arch.more")} title={t("arch.more")} onClick={() => void zoomIn()}>
        <PlusIcon aria-hidden className="size-3.5" />
      </PlainButton>
      <PlainButton aria-label={t("arch.fit")} title={t("arch.fit")} onClick={() => void fitView(FIT_OPTIONS)}>
        <ScanIcon aria-hidden className="size-3.5" />
      </PlainButton>
    </div>
  );
}

function TopologyInner({
  plan,
  selectedId,
  onSelect,
}: {
  plan: PlanState;
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  const { fitView } = useReactFlow();
  const box = useRef<HTMLDivElement>(null);
  const [vertical, setVertical] = useState(false);
  const { nodes, edges } = useMemo(() => layoutPlan(plan, selectedId, onSelect, vertical), [plan, selectedId, onSelect, vertical]);
  const planId = plan.lead.id;
  const countKey = plan.items.length;

  useEffect(() => {
    const id = requestAnimationFrame(() => void fitView(FIT_OPTIONS));
    return () => cancelAnimationFrame(id);
  }, [planId, countKey, vertical, fitView]);

  // A coluna do mapa muda de largura com a janela e com os painéis: sem enquadrar de novo, ele abre cortado.
  useEffect(() => {
    if (!box.current || typeof ResizeObserver === "undefined") return;
    let frame = 0;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry!.contentRect;
      setVertical(width < height);
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => void fitView(FIT_OPTIONS));
    });
    observer.observe(box.current);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [fitView]);

  return (
    <div ref={box} className="orch-canvas h-full min-h-[22rem] w-full overflow-hidden rounded-xl border border-line">
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        fitView
        fitViewOptions={FIT_OPTIONS}
        minZoom={0.2}
        maxZoom={1.5}
        nodesDraggable={false}
        nodesConnectable={false}
        elementsSelectable={false}
        proOptions={{ hideAttribution: true }}
      >
        <Background
          variant={BackgroundVariant.Dots}
          gap={20}
          size={1.25}
          color="color-mix(in oklch, var(--color-fg) 14%, transparent)"
        />
        <CanvasControls />
      </ReactFlow>
    </div>
  );
}

/** Mapa vivo interativo do plano: Coordenador + entregas + dependências + atividade em tempo real. */
export function PlanTopology({
  plan,
  selectedId,
  onSelect,
}: {
  plan: PlanState;
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  return (
    <ReactFlowProvider>
      <TopologyInner plan={plan} selectedId={selectedId} onSelect={onSelect} />
    </ReactFlowProvider>
  );
}
