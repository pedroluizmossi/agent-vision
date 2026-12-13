import { CopyIcon, ExternalLinkIcon, LinkIcon, PanelRightOpenIcon, SendIcon } from "lucide-react";
import type { WorkItem } from "@/api";
import type { ActionContext, ActionDef } from "@/lib/actions";
import { externalHttpsUrl } from "@/lib/links";

/**
 * As operações de um work item de fora (GitHub, Azure DevOps, fontes de plugin), declaradas uma vez. Não é o
 * item planejado (`planned`): as regras são outras. O alvo é só dado; quem executa é o `WorkItemActionHost`.
 * Trazer para o planejamento fica na tela que lista (`BringItems`), que escolhe o projeto e acompanha a importação.
 */
export type WorkItemTarget = { kind: "work-item"; projectId: string; provider: string; item: WorkItem };

export function isWorkItemTarget(value: unknown): value is WorkItemTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "work-item"
    && "item" in value && !!value.item && "projectId" in value && typeof value.projectId === "string";
}

export const workItemOf = ({ payload }: Pick<ActionContext, "payload">) => isWorkItemTarget(payload) ? payload : undefined;

const workItem = (id: string, title: string, icon: ActionDef["icon"], [group, order]: [number, number],
  rule: (target: WorkItemTarget) => boolean = () => true): ActionDef => ({
  id, title, icon, category: "view", contextual: true,
  menu: { kind: "work-item", group, order },
  visible: (ctx) => { const target = workItemOf(ctx); return !!target && rule(target); },
});

export const WORK_ITEM_ACTIONS: ActionDef[] = [
  workItem("workItem.open", "board.open", PanelRightOpenIcon, [0, 0]),
  workItem("workItem.copyId", "contextMenu.copyId", CopyIcon, [1, 0]),
  workItem("workItem.copyUrl", "contextMenu.copyUrl", LinkIcon, [1, 1], ({ item }) => !!item.url),
  // O Delegar com o projeto e o item já escolhidos (o item inteiro, com descrição e anexos).
  workItem("workItem.delegate", "workItems.delegate", SendIcon, [2, 0]),
  // Só endereço https: a URL é de quem escreveu o item.
  workItem("workItem.openInBrowser", "workItems.openInBrowser", ExternalLinkIcon, [2, 1], ({ item }) => !!externalHttpsUrl(item.url)),
];
