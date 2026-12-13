import { PencilIcon, TrashIcon } from "lucide-react";
import type { Service } from "@/api";
import type { ActionContext, ActionDef } from "@/lib/actions";
import { isTarget } from "@/lib/action-target";

/**
 * Editar e apagar um serviço cadastrado, declarados uma vez. Subir, parar, reiniciar e preparar ficam em
 * `app-actions.ts`, com as teclas da janela Serviços. O alvo é `{ kind: "service", id, service? }`; editar e
 * apagar precisam do serviço carregado. Quem executa é o `ServiceActionHost`, dono do editor e da confirmação.
 * Criar é o formulário da janela; buscar e rolar o log são estado dela.
 */
export const serviceOf = ({ payload }: Pick<ActionContext, "payload">): Service | undefined =>
  isTarget(payload, "service") && payload.service?.id === payload.id ? payload.service : undefined;

const service = (id: string, title: string, icon: ActionDef["icon"], order: number, extra: Partial<ActionDef> = {}): ActionDef => ({
  id, title, icon, category: "services", contextual: true, palette: false,
  menu: { kind: "service", group: 1, order },
  visible: (ctx) => !!serviceOf(ctx),
  ...extra,
});

export const SERVICE_ACTIONS: ActionDef[] = [
  service("services.edit", "services.edit", PencilIcon, 0),
  service("services.delete", "services.delete", TrashIcon, 1, { destructive: true }),
];
