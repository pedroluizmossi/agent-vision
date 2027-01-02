import { useEffect, useMemo, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import {
  Background, BackgroundVariant, Handle, MarkerType, Panel, Position, ReactFlow, ReactFlowProvider, useReactFlow,
  type Edge, type Node, type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import {
  BlocksIcon, BotIcon, CircleAlertIcon, CircleHelpIcon, GitBranchIcon, GlobeIcon, MergeIcon, MinusIcon, MonitorIcon, PlusIcon, RepeatIcon, ShieldCheckIcon, ScanIcon, SplitIcon,
  SquareTerminalIcon, UserCheckIcon,
  type LucideIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { WorkflowDiagnostic } from "@/api";
import { useElementWidth } from "@/hooks/use-element-width";
import { cx } from "@/lib/cx";
import { fieldText, stepEdges, stepLevels, stepOfPath, type StepDoc, type StepType } from "@/lib/workflow-doc";
import { inputOf } from "@/lib/workflow-machine";
import { PlainButton } from "@/components/PlainButton";

export const STEP_ICON: Record<StepType, LucideIcon> = {
  agent: BotIcon,
  confirm: UserCheckIcon,
  tool: BlocksIcon,
  reduce: MergeIcon,
  http: GlobeIcon,
  command: SquareTerminalIcon,
  unknown: CircleHelpIcon,
};

const COLUMN = 272;
const ROW = 128;
const FIT = { padding: 24, maxZoom: 1 };
// O React Flow segue o modo claro ou escuro do sistema; o desenho segue o do app, como o resto da tela.
const THEME = { colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties;

type StepNode = Node<{ step: StepDoc; broken: boolean; selected: boolean; onSelect: () => void }, "step">;

/** Quem faz o passo, numa linha: o nível, a CLI, o preset, a ferramenta ou a pergunta. */
function useDetail(step: StepDoc): string {
  const { t } = useTranslation();
  const field = (key: string) => fieldText(step.fields, key);
  if (step.type === "agent") {
    const level = field("level");
    if (level) return level.includes("{{") ? t("workflows.editor.levelByItem") : t(`levels.${level}`, { defaultValue: level });
    return field("agent") ?? field("preset") ?? "";
  }
  if (step.type === "confirm") return field("message") ?? "";
  if (step.type === "tool") return field("tool") ?? "";
  if (step.type === "reduce") return t(`workflows.op.${field("op") ?? "concat"}`, { defaultValue: field("op") ?? "" });
  return field("url") ?? "";
}

function StepCard({ data: { step, broken, selected, onSelect } }: NodeProps<StepNode>) {
  const { t } = useTranslation();
  const Icon = STEP_ICON[step.type];
  const detail = useDetail(step);
  const full = ["full", "edit", "unattended"].includes(fieldText(step.fields, "permission") ?? "");
  const machine = step.type === "agent" ? fieldText(step.fields, "machine") : undefined;
  const marks: [boolean, LucideIcon, string][] = [
    [!!machine, MonitorIcon, "workflows.editor.markMachine"],
    [step.fields.for_each !== undefined, RepeatIcon, "workflows.editor.markLoop"],
    [step.fields.when !== undefined, SplitIcon, "workflows.editor.markWhen"],
    [step.fields.worktree === true, GitBranchIcon, "workflows.editor.markWorktree"],
    [step.fields.review !== undefined, ShieldCheckIcon, "workflows.editor.markReview"],
  ];
  return (
    <div className={cx("border-line w-52 rounded-lg border", selected && "border-primary outline-primary outline-1")}>
      <Handle type="target" position={Position.Left} isConnectable={false} className="opacity-0" />
      <Handle type="source" position={Position.Right} isConnectable={false} className="opacity-0" />
      {/* O nó que não se arrasta nem se seleciona fica com `pointer-events: none`, e o clique cairia no fundo. */}
      <PlainButton aria-pressed={selected} onClick={onSelect} className="nodrag pointer-events-auto flex w-full cursor-pointer flex-col gap-1 p-3 text-start">
        <span className="text-muted-fg flex items-center gap-1.5 text-xs">
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span className="truncate">{t(`workflows.type.${step.type}`)}</span>
          <span className="ms-auto flex shrink-0 items-center gap-1">
            {marks.map(([on, Mark, key]) => on && (
              <span key={key} title={t(key)}><Mark aria-hidden className="size-3.5" /><span className="sr-only">{t(key)}</span></span>
            ))}
            {broken && <span title={t("workflows.editor.hasErrors")}><CircleAlertIcon aria-hidden className="text-failed size-3.5" /><span className="sr-only">{t("workflows.editor.hasErrors")}</span></span>}
          </span>
        </span>
        <strong className={cx("truncate text-sm font-semibold", !step.label && "text-muted-fg")}>{step.label || t("workflows.editor.noId")}</strong>
        <span className="text-muted-fg truncate text-xs">
          {[machine && !inputOf(machine) ? machine : "", detail, full && step.type === "agent" ? t("workflows.permission.full") : ""].filter(Boolean).join(" · ") || " "}
        </span>
      </PlainButton>
    </div>
  );
}

const nodeTypes = { step: StepCard };

function Flow({ steps, problems, selected, width, onSelect }: CanvasProps & { width: number }) {
  const { t } = useTranslation();
  const flow = useReactFlow();
  const edges = useMemo(() => stepEdges(steps), [steps]);
  const nodes = useMemo<StepNode[]>(() => {
    const levels = stepLevels(steps.length, edges);
    const broken = new Set(problems.filter((p) => p.severity === "error").map((p) => stepOfPath(p.path)));
    const rows = new Map<number, number>();
    const perLevel = (level: number) => levels.filter((l) => l === level).length;
    return steps.map((step, i) => {
      const level = levels[i]!;
      const row = rows.get(level) ?? 0;
      rows.set(level, row + 1);
      return {
        id: String(i),
        type: "step",
        position: { x: level * COLUMN, y: (row - (perLevel(level) - 1) / 2) * ROW },
        data: { step, broken: broken.has(i), selected: i === selected, onSelect: () => onSelect(i) },
        // O tamanho aproximado do cartão: sem ele, o desenho só aparece depois de medido.
        initialWidth: 208,
        initialHeight: 84,
        draggable: false,
        selectable: false,
      };
    });
  }, [steps, edges, problems, selected, onSelect]);
  const lines = useMemo<Edge[]>(() => edges.map(({ source, target }) => ({
    id: `${source}-${target}`,
    source: String(source),
    target: String(target),
    style: { stroke: "var(--ui-input)" },
    markerEnd: { type: MarkerType.ArrowClosed, color: "var(--ui-input)" },
  })), [edges]);
  // Um passo a mais ou a menos, ou o painel ao lado abrindo, muda o que cabe: o desenho volta a caber inteiro.
  useEffect(() => {
    const frame = requestAnimationFrame(() => void flow.fitView(FIT));
    return () => cancelAnimationFrame(frame);
  }, [flow, width, steps.length]);
  return (
    <ReactFlow style={THEME} nodes={nodes} edges={lines} nodeTypes={nodeTypes} fitView fitViewOptions={FIT} minZoom={0.3} maxZoom={1.5}
      nodesConnectable={false} nodesFocusable={false} edgesFocusable={false} aria-label={t("workflows.editor.canvas")} onPaneClick={() => onSelect(null)}
      proOptions={{ hideAttribution: true }}>
      <Background variant={BackgroundVariant.Dots} gap={18} size={1} color="var(--ui-border)" />
      <Panel position="bottom-left" className="flex gap-1">
        {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, () => flow.fitView(FIT)]] as const).map(([key, Icon, act]) => (
          <Button key={key} aria-label={t(`workflows.editor.${key}`)} title={t(`workflows.editor.${key}`)} onClick={() => void act()}>
            <Icon aria-hidden className="size-4" />
          </Button>
        ))}
      </Panel>
    </ReactFlow>
  );
}

interface CanvasProps {
  steps: readonly StepDoc[];
  problems: readonly WorkflowDiagnostic[];
  selected: number | null;
  onSelect: (index: number | null) => void;
}

/** O desenho do workflow: um cartão por passo, da esquerda para a direita na ordem em que rodam. Só mostra e escolhe. */
export function WorkflowCanvas(props: CanvasProps) {
  const [area, width] = useElementWidth<HTMLDivElement>(0);
  return (
    <div ref={area} className="h-full">
      <ReactFlowProvider><Flow {...props} width={width} /></ReactFlowProvider>
    </div>
  );
}
