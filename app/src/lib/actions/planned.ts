import {
  CheckCheckIcon, CheckIcon, CopyIcon, ExternalLinkIcon, ListPlusIcon, MessageSquareReplyIcon, PencilIcon, PlayIcon,
  RotateCcwIcon, ScissorsIcon, SparklesIcon, UndoIcon,
} from "lucide-react";
import type { PlannedWorkItem } from "@/api";
import type { ActionContext, ActionDef } from "@/lib/actions";
import { awaitsIntegration, canExecute, childrenAccepted, pendingDependencies, type WorkIndex } from "@/lib/planned-work";

/**
 * As operações de um item planejado (o Plano e o Trabalho do quadro, a lateral, o detalhe), declaradas uma
 * vez. O alvo é só dado: o item e o índice de quem chama (filhos, dependências). Quem executa é o
 * `PlannedWorkActionHost`, montado no shell, dono do diálogo de resposta, do editor e da confirmação de
 * feito. Abrir o detalhe depende da tela: o shell leva ao Plano do projeto, e o quadro aberto assume
 * `planned.open` para abrir o item onde está.
 *
 * Os work items de fora (GitHub, Azure DevOps, plugins) são outro alvo (`work-item`): outras regras.
 */
export type PlannedTarget = { kind: "planned"; item: PlannedWorkItem; index: WorkIndex; integrated?: boolean };

export function isPlannedTarget(value: unknown): value is PlannedTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "planned"
    && "item" in value && !!value.item && "index" in value && !!value.index;
}

export const plannedOf = ({ payload }: Pick<ActionContext, "payload">) => isPlannedTarget(payload) ? payload : undefined;

const childrenOf = ({ item, index }: PlannedTarget) => index.items.filter((work) => work.parent_id === item.id);

/** Feito fora do agent-vision: sem execução, aberto ou em andamento, e sem filhos (feature e épico). */
export function canMarkDone(item: PlannedWorkItem, children: number) {
  return !item.execution_id && (item.status === "open" || item.status === "in_progress") &&
    (item.kind === "task" || children === 0);
}

/**
 * Aceitar agora: em revisão, com os filhos aceitos, sem dependência pendente e, se a integração é exigida,
 * feita pelo daemon ou confirmada (`integrated`, do detalhe). Sem isso, quem chama abre o detalhe, que diz o que falta.
 */
export function acceptable({ item, index, integrated }: PlannedTarget) {
  return item.status === "in_review" && item.blocked !== "pending_merge" && childrenAccepted(item, index.items)
    && pendingDependencies(item, index.byId).length === 0 && (!awaitsIntegration(item) || !!integrated);
}

type Def = Omit<ActionDef, "category" | "contextual" | "menu" | "visible"> & {
  menu?: [group: number, order: number];
  visible?: (target: PlannedTarget) => boolean;
};

const planned = ({ menu, visible, ...def }: Def): ActionDef => ({
  ...def,
  category: "board",
  contextual: true,
  menu: menu && { kind: "planned", group: menu[0], order: menu[1] },
  visible: (ctx) => { const target = plannedOf(ctx); return !!target && (visible?.(target) ?? true); },
});

const title = (target: PlannedTarget | undefined) => target ? { title: target.item.title } : {};

export const PLANNED_ACTIONS: ActionDef[] = [
  planned({ id: "planned.open", title: "board.open", icon: ExternalLinkIcon, menu: [0, 0] }),
  planned({ id: "planned.copyId", title: "contextMenu.copyId", icon: CopyIcon, menu: [0, 1] }),
  planned({
    id: "planned.accept", title: "boardPlan.accept", icon: CheckIcon, menu: [1, 0],
    visible: ({ item }) => item.status === "in_review",
    enabled: (ctx) => { const target = plannedOf(ctx); return !!target && acceptable(target); },
    confirm: (ctx) => ["plannedWork.confirmAccept", title(plannedOf(ctx))],
  }),
  // Devolver com um pedido de ajuste; esperando o usuário, responder à execução.
  planned({
    id: "planned.requestChanges", title: "plannedWork.requestChanges", icon: UndoIcon, menu: [1, 1],
    visible: ({ item }) => item.status === "in_review",
  }),
  planned({
    id: "planned.reply", title: "plannedWork.reply", icon: MessageSquareReplyIcon, menu: [1, 1],
    visible: ({ item }) => item.status === "waiting" && !!item.execution_id,
  }),
  planned({
    id: "planned.execute", title: "boardPlan.delegate", icon: PlayIcon, menu: [1, 2],
    visible: ({ item }) => canExecute(item),
    titleFor: (ctx) => {
      const item = plannedOf(ctx)?.item;
      if (!item) return;
      if (item.kind === "task") return item.execution_id ? "boardPlan.retry" : "boardPlan.delegate";
      return item.execution_id ? "plannedWork.coordinateAgain" : `plannedWork.coordinate.${item.kind}`;
    },
  }),
  // Quebrar a feature ou o épico ainda sem filhos: o editor, com o pedido pronto no assistente.
  planned({
    id: "planned.split", title: "boardPlan.split", icon: ScissorsIcon, menu: [2, 0],
    visible: (x) => x.item.kind !== "task" && x.item.status !== "accepted" && childrenOf(x).length === 0,
  }),
  // Item sem critérios de aceite: o editor, com o pedido de sugestão pronto no assistente. Nada é gravado
  // sem o usuário aplicar e salvar.
  planned({
    id: "planned.criteria", title: "plannedWork.suggestCriteria", icon: SparklesIcon, menu: [2, 0],
    visible: ({ item }) => item.status !== "accepted" && item.criteria.length === 0,
  }),
  planned({ id: "planned.edit", title: "plannedWork.edit", icon: PencilIcon, menu: [2, 1] }),
  planned({
    id: "planned.child", title: "contextMenu.child", icon: ListPlusIcon, menu: [2, 2],
    visible: ({ item }) => item.kind !== "task" && item.status !== "accepted",
  }),
  planned({
    id: "planned.markDone", title: "plannedWork.markDone", icon: CheckCheckIcon, menu: [3, 0],
    visible: (x) => canMarkDone(x.item, childrenOf(x).length),
    enabled: (ctx) => { const x = plannedOf(ctx); return !!x && pendingDependencies(x.item, x.index.byId).length === 0; },
  }),
  planned({
    id: "planned.reopen", title: "plannedWork.reopen", icon: RotateCcwIcon, menu: [3, 1],
    visible: ({ item }) => item.status === "accepted",
    confirm: (ctx) => ["plannedWork.confirmReopen", title(plannedOf(ctx))],
  }),
];
