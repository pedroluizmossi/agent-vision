import type { ActionTarget } from "@/lib/action-target";
import type { ActionContext, ActionDef } from "@/lib/actions";

type Kind = ActionTarget["kind"];
type Of<T> = (ctx: Pick<ActionContext, "payload">) => T | undefined;

/**
 * O leitor do alvo `{ kind, [campo]: objeto }` de um recurso (vínculo, conexão, skill, plugin...). Só confere a
 * forma: as regras ficam nas ações e no host.
 */
export function targetReader<T extends { kind: Kind }>(kind: T["kind"], field: Exclude<keyof T, "kind"> & string): Of<T> {
  const is = (value: unknown): value is T => {
    if (!value || typeof value !== "object" || !("kind" in value) || value.kind !== kind) return false;
    const inner = (value as Record<string, unknown>)[field];
    return !!inner && typeof inner === "object";
  };
  return ({ payload }) => (is(payload) ? payload : undefined);
}

/**
 * Definições de ação sobre um tipo de alvo: aparecem no menu dele (`menu.kind`) e só valem com o alvo. `rule` some
 * com a ação quando o estado do recurso não a admite (desligar o que já está desligado, por exemplo).
 */
export function resourceAction<T>(kind: Kind, of: Of<T>, category: ActionDef["category"] = "view") {
  return (id: string, title: string, icon: ActionDef["icon"], [group, order]: [number, number],
    { rule, ...extra }: Partial<ActionDef> & { rule?: (target: T) => boolean } = {}): ActionDef => ({
    id, title, icon, category, contextual: true,
    menu: { kind, group, order },
    visible: (ctx) => {
      const target = of(ctx);
      return !!target && (rule?.(target) ?? true);
    },
    ...extra,
  });
}
