import { useCallback, useEffect, useState } from "react";
import { invalidateActions, useActionHandler, type ActionContext } from "@/lib/actions";

/**
 * As operações em andamento de um host, por chave (`op:id`). Mudou? Botões e menus abertos releem a ação, que
 * fica desligada para aquele alvo enquanto roda.
 */
export function useBusyKeys() {
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { invalidateActions(); }, [busy]);
  const track = useCallback(<T,>(key: string, work: () => Promise<T>) => {
    setBusy((prev) => new Set(prev).add(key));
    return work().finally(() => setBusy((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    }));
  }, []);
  return { busy, track };
}

/**
 * Trata uma ação de recurso: lê o alvo com `of` e roda; sem o alvo, a ação não se aplica. `enabled` desliga a ação
 * para o alvo (uma operação dele em andamento). `id` nulo não registra (uma tela fechada). Chame sempre na mesma
 * ordem, como qualquer hook.
 */
export function useTargetHandler<T>(id: string | null, of: (ctx: Pick<ActionContext, "payload">) => T | undefined,
  run: (target: T, ctx: ActionContext) => unknown, enabled?: (target: T) => boolean) {
  useActionHandler(id, (ctx) => {
    const target = of(ctx);
    if (!target) return false;
    void run(target, ctx);
  }, enabled && ((ctx) => {
    const target = of(ctx);
    return !!target && enabled(target);
  }));
}
